//! `sai anchor`: deterministic symbol anchors and their staleness verdicts.

use crate::{CliError, CliResult};
use saispace_core::anchor::{AnchorKind, index_repo};
use saispace_core::db::memory_anchors::MemoryAnchor;
use saispace_core::db::symbol_anchors::AnchorStatus;
use saispace_core::{Db, default_db_path, short_id};
use std::process::{Command, ExitCode};

#[derive(clap::Args)]
pub struct IndexArgs {
    #[arg(long, help = "Reparse every supported file")]
    pub full: bool,
    #[arg(long, help = "Only parse changed files (default)")]
    pub incremental: bool,
}

#[derive(clap::Args)]
pub struct AddArgs {
    pub memory_id: String,
    #[arg(long, help = "Qualified symbol name, e.g. impl::method")]
    pub symbol: String,
    #[arg(long, help = "File that contains the symbol")]
    pub file: String,
    #[arg(long, default_value = "body", value_parser = ["body", "signature", "file"])]
    pub kind: String,
    #[arg(
        long,
        value_name = "SYMBOL",
        help = "Old symbol this one replaces, for a symbol that moved"
    )]
    pub replace: Option<String>,
    #[arg(
        long,
        value_name = "PATH",
        help = "File that contained the replaced symbol (default: --file)"
    )]
    pub replace_file: Option<String>,
}

#[derive(clap::Args)]
pub struct RefreshArgs {
    #[arg(long, help = "Show the hash and commit behind every verdict")]
    pub explain: bool,
}

/// # Errors
///
/// Returns an error if the database or the repository cannot be read.
pub fn run(command: &super::AnchorCommand) -> CliResult<ExitCode> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let db_path = default_db_path()?;
    let cwd = std::env::current_dir()?;
    let root = saispace_core::db::memory_anchors::repo_root(&cwd)
        .unwrap_or_else(|| saispace_rules::find_root(&cwd));

    match command {
        super::AnchorCommand::Index(args) => {
            if args.full && args.incremental {
                return Err(CliError::Usage(
                    "--full and --incremental are mutually exclusive".to_string(),
                ));
            }
            let db = runtime.block_on(Db::open(&db_path))?;
            let report = runtime.block_on(index_repo(&db, &root, args.full))?;
            out!(
                "indexed {} file(s), {} symbol(s), {} skipped, {} removed",
                report.parsed,
                report.symbols,
                report.skipped,
                report.removed
            );
        }
        super::AnchorCommand::Add(args) => {
            let db = runtime.block_on(Db::open(&db_path))?;
            runtime.block_on(add(&db, &root, args))?;
        }
        super::AnchorCommand::Refresh(args) => {
            let db = runtime.block_on(Db::open(&db_path))?;
            let _ = runtime.block_on(index_repo(&db, &root, false))?;
            let report = runtime.block_on(db.refresh_symbol_anchors())?;
            print_rows(&report.rows, args.explain);
            out!("checked {} anchor(s)", report.checked);
            if report.unwritten > 0 {
                out!(
                    "{} anchor(s) changed while checking; run the refresh again",
                    report.unwritten
                );
            }
        }
        super::AnchorCommand::Explain { memory_id } => {
            let db = runtime.block_on(Db::open(&db_path))?;
            let memory_id = runtime.block_on(db.resolve_memory_id(memory_id))?;
            runtime.block_on(db.get_memory(memory_id))?;
            let mut rows = runtime.block_on(db.symbol_anchor_status(memory_id))?;
            for row in &mut rows {
                if row.repo_root.is_empty() {
                    continue;
                }
                let repo = std::path::PathBuf::from(&row.repo_root);
                if !repo.is_dir() {
                    continue;
                }
                // Keep the commit that was recorded when the anchor was made;
                // a later cosmetic commit must not replace it.
                let recorded_ok = row
                    .commit
                    .as_deref()
                    .is_some_and(|commit| commit_exists(&repo, commit));
                if !recorded_ok && let Some(commit) = causing_commit(&repo, &row.file_path) {
                    row.commit = Some(commit);
                }
            }
            let file_anchors = runtime.block_on(db.memory_anchors_live(memory_id))?;
            if rows.is_empty() && file_anchors.is_empty() {
                out!("no anchors for {}", short_id(memory_id));
            }
            print_rows(&rows, true);
            print_file_anchors(&file_anchors, memory_id);
        }
        super::AnchorCommand::Status { memory_id } => {
            let db = runtime.block_on(Db::open(&db_path))?;
            if let Some(memory_id) = memory_id {
                let memory_id = runtime.block_on(db.resolve_memory_id(memory_id))?;
                runtime.block_on(db.get_memory(memory_id))?;
                let rows = runtime.block_on(db.symbol_anchor_status(memory_id))?;
                print_rows(&rows, false);
                let file_anchors = runtime.block_on(db.memory_anchors_live(memory_id))?;
                print_file_anchors(&file_anchors, memory_id);
            } else {
                let rows = runtime.block_on(db.all_symbol_anchor_status())?;
                print_rows(&rows, false);
            }
        }
        super::AnchorCommand::Backfill => {
            let db = runtime.block_on(Db::open(&db_path))?;
            let moved = runtime.block_on(db.backfill_file_anchors())?;
            out!("resolved {moved} legacy file anchor(s)");
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// The old symbol may live on a path that is now a compatibility symlink: the
/// historical lookup needs the name the memory used, not its target.
fn normalized_historical_file(root: &std::path::Path, file: &str) -> CliResult<String> {
    let root = root
        .canonicalize()
        .map_err(|_| CliError::Usage(format!("{} does not exist", root.display())))?;
    let path = std::path::Path::new(file);
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let name = absolute
        .file_name()
        .ok_or_else(|| CliError::Usage(format!("{file} is outside {}", root.display())))?;
    let parent = absolute
        .parent()
        .ok_or_else(|| CliError::Usage(format!("{file} is outside {}", root.display())))?
        .canonicalize()
        .map_err(|_| CliError::Usage(format!("{file} does not exist in {}", root.display())))?;
    let candidate = parent.join(name);
    if !candidate.starts_with(&root) {
        return Err(CliError::Usage(format!(
            "{file} is outside {}",
            root.display()
        )));
    }
    Ok(candidate
        .strip_prefix(&root)
        .map_err(|_| CliError::Usage(format!("{file} is outside {}", root.display())))?
        .components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/"))
}

/// An old path may already be gone from disk when its symbol moves. A
/// relative path is resolved from where the command runs, like `--file`, so
/// `--replace-file a.rs` from `src/` names `src/a.rs`.
fn normalized_gone_file(root: &std::path::Path, file: &str) -> CliResult<String> {
    let root = root
        .canonicalize()
        .map_err(|_| CliError::Usage(format!("{} does not exist", root.display())))?;
    let path = std::path::Path::new(file);
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let Some(_) = absolute.file_name() else {
        return Err(CliError::Usage(format!(
            "{file} is outside {}",
            root.display()
        )));
    };
    // Moving the file may have removed its directory too: resolve the deepest
    // ancestor that still exists and append the rest of the path untouched.
    let mut missing: Vec<std::ffi::OsString> = Vec::new();
    let mut existing: &std::path::Path = &absolute;
    while !existing.exists() {
        let Some(name) = existing.file_name() else {
            return Err(CliError::Usage(format!(
                "{file} is outside {}",
                root.display()
            )));
        };
        missing.push(name.to_os_string());
        existing = existing
            .parent()
            .ok_or_else(|| CliError::Usage(format!("{file} is outside {}", root.display())))?;
    }
    let mut candidate = existing
        .canonicalize()
        .map_err(|_| CliError::Usage(format!("{file} does not exist in {}", root.display())))?;
    for part in missing.iter().rev() {
        candidate.push(part);
    }
    let relative = candidate
        .strip_prefix(&root)
        .map_err(|_| CliError::Usage(format!("{file} is outside {}", root.display())))?;
    Ok(relative
        .components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/"))
}

async fn add(db: &Db, root: &std::path::Path, args: &AddArgs) -> CliResult<()> {
    let memory_id = db.resolve_memory_id(&args.memory_id).await?;
    let kind = AnchorKind::parse(&args.kind)
        .ok_or_else(|| CliError::Usage(format!("unknown anchor kind '{}'", args.kind)))?;
    if args.replace_file.is_some() && args.replace.is_none() {
        return Err(CliError::Usage(
            "--replace-file needs --replace <old symbol>".to_string(),
        ));
    }
    if args.replace.is_some() && kind == AnchorKind::File {
        return Err(CliError::Usage(
            "--replace only applies to body and signature anchors".to_string(),
        ));
    }
    let file = normalized_file(root, &args.file)?;
    if kind == AnchorKind::File {
        // The file anchor validates and hashes its own file; a broken
        // unrelated directory must not block it.
        db.add_file_anchor(memory_id, root, &file).await?;
    } else {
        let _ = index_repo(db, root, false).await?;
        let repo = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
        let repo_root = saispace_core::db::memory_anchors::root_key(&repo);
        let Some(symbol_id) = db.symbol_id(&repo_root, &file, &args.symbol).await? else {
            return Err(CliError::Usage(format!(
                "symbol '{}' not found in {}; run `sai anchor index` first",
                args.symbol, file
            )));
        };
        if let Some(old_symbol) = args.replace.as_deref() {
            let old_file = match args.replace_file.as_deref() {
                Some(path) => normalized_historical_file(root, path)
                    .or_else(|_| normalized_gone_file(root, path))?,
                None => file.clone(),
            };
            // The memory's own binding wins over a same-named symbol in a
            // different checkout; the repository lookup is the fallback.
            let old_id = match db
                .symbol_id_anywhere(memory_id, &repo_root, &old_file, old_symbol)
                .await?
            {
                Some(id) => Some(id),
                None => db.symbol_id_any(&repo_root, &old_file, old_symbol).await?,
            };
            let Some(old_id) = old_id else {
                return Err(CliError::Usage(format!(
                    "old symbol '{old_symbol}' not found in {old_file}"
                )));
            };
            db.replace_symbol_anchor(memory_id, old_id, symbol_id, kind)
                .await?;
            out!(
                "replaced {} on {} with {} in {} ({})",
                short_id(memory_id),
                old_symbol,
                args.symbol,
                file,
                kind.as_str()
            );
            return Ok(());
        }
        db.add_symbol_anchor(memory_id, symbol_id, kind).await?;
    }
    out!(
        "anchored {} to {} ({})",
        short_id(memory_id),
        args.symbol,
        kind.as_str()
    );
    Ok(())
}

fn normalized_file(root: &std::path::Path, file: &str) -> CliResult<String> {
    let path = std::path::Path::new(file);
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    saispace_core::db::memory_anchors::relative_posix(root, &absolute)
        .ok_or_else(|| CliError::Usage(format!("{file} does not exist in {}", root.display())))
}

fn commit_exists(root: &std::path::Path, commit: &str) -> bool {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(root)
        .args(["cat-file", "-e", &format!("{commit}^{{commit}}")])
        .env("GIT_TERMINAL_PROMPT", "0");
    for var in saispace_core::git_history::REPO_ENV_VARS {
        command.env_remove(var);
    }
    command.output().is_ok_and(|output| output.status.success())
}

fn causing_commit(root: &std::path::Path, file: &str) -> Option<String> {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(root)
        .args([
            "--literal-pathspecs",
            "log",
            "-1",
            "--format=%H",
            "--",
            file,
        ])
        .env("GIT_TERMINAL_PROMPT", "0");
    for var in saispace_core::git_history::REPO_ENV_VARS {
        command.env_remove(var);
    }
    let output = command.output().ok()?;
    let commit = String::from_utf8_lossy(&output.stdout).trim().to_string();
    output
        .status
        .success()
        .then_some(commit)
        .filter(|s| !s.is_empty())
}

fn print_file_anchors(anchors: &[MemoryAnchor], memory_id: uuid::Uuid) {
    if anchors.is_empty() {
        return;
    }
    out!("file | path | verdict");
    for anchor in anchors {
        out!(
            "{} | {} | {}",
            short_id(memory_id),
            anchor.file_path,
            anchor.state.as_str()
        );
    }
}

fn print_rows(rows: &[AnchorStatus], explain: bool) {
    out!("memory | symbol | verdict | reason");
    for row in rows {
        out!(
            "{} | {} | {} | {}",
            short_id(row.memory_id),
            row.qualified_name,
            row.verdict,
            row.reason.as_deref().unwrap_or("-")
        );
        if explain {
            out!(
                "  {}:{} anchor_hash={} current_hash={} reason={} commit={}",
                row.file_path,
                row.kind,
                row.anchor_hash,
                row.observed_hash,
                row.reason.as_deref().unwrap_or("-"),
                row.commit.as_deref().unwrap_or("-")
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn historical_file_keeps_the_symlink_name() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("src")).expect("src");
        std::fs::write(dir.path().join("src/current.rs"), "fn f() {}\n").expect("write");
        std::os::unix::fs::symlink("current.rs", dir.path().join("src/old.rs")).expect("symlink");

        let link = dir.path().join("src/old.rs");
        let link = link.to_str().expect("utf8");
        assert_eq!(
            normalized_historical_file(dir.path(), link).expect("historical"),
            "src/old.rs"
        );
        assert_eq!(
            normalized_file(dir.path(), link).expect("current"),
            "src/old.rs"
        );
    }
}
