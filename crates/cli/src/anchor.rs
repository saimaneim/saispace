//! `sai anchor`: deterministic symbol anchors and their staleness verdicts.

use crate::{CliError, CliResult};
use saispace_core::anchor::{AnchorKind, index_repo};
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
            let memory_id = runtime.block_on(db.resolve_memory_id(&args.memory_id))?;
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
            let file = normalized_file(&root, &args.file)?;
            let _ = runtime.block_on(index_repo(&db, &root, false))?;
            if kind == AnchorKind::File {
                runtime.block_on(db.add_file_anchor(memory_id, &root, &file))?;
            } else {
                let repo = root.canonicalize().unwrap_or_else(|_| root.clone());
                let repo_root = repo.to_string_lossy().to_string();
                let Some(symbol_id) =
                    runtime.block_on(db.symbol_id(&repo_root, &file, &args.symbol))?
                else {
                    return Err(CliError::Usage(format!(
                        "symbol '{}' not found in {}; run `sai anchor index` first",
                        args.symbol, file
                    )));
                };
                if let Some(old_symbol) = args.replace.as_deref() {
                    let old_file = match args.replace_file.as_deref() {
                        Some(path) => normalized_file(&root, path)
                            .or_else(|_| normalized_gone_file(&root, path))?,
                        None => file.clone(),
                    };
                    let Some(old_id) =
                        runtime.block_on(db.symbol_id_any(&repo_root, &old_file, old_symbol))?
                    else {
                        return Err(CliError::Usage(format!(
                            "old symbol '{old_symbol}' not found in {old_file}"
                        )));
                    };
                    runtime.block_on(db.replace_symbol_anchor(memory_id, old_id, symbol_id, kind))?;
                    out!(
                        "replaced {} on {} with {} in {} ({})",
                        short_id(memory_id),
                        old_symbol,
                        args.symbol,
                        file,
                        kind.as_str()
                    );
                    return Ok(ExitCode::SUCCESS);
                }
                runtime.block_on(db.add_symbol_anchor(memory_id, symbol_id, kind))?;
            }
            out!(
                "anchored {} to {} ({})",
                short_id(memory_id),
                args.symbol,
                kind.as_str()
            );
        }
        super::AnchorCommand::Refresh(args) => {
            let db = runtime.block_on(Db::open(&db_path))?;
            let _ = runtime.block_on(index_repo(&db, &root, false))?;
            let report = runtime.block_on(db.refresh_symbol_anchors())?;
            print_rows(&report.rows, args.explain);
            out!("checked {} anchor(s)", report.checked);
        }
        super::AnchorCommand::Explain { memory_id } => {
            let db = runtime.block_on(Db::open(&db_path))?;
            let memory_id = runtime.block_on(db.resolve_memory_id(memory_id))?;
            let mut rows = runtime.block_on(db.symbol_anchor_status(memory_id))?;
            for row in &mut rows {
                if row.repo_root.is_empty() {
                    continue;
                }
                let repo = std::path::PathBuf::from(&row.repo_root);
                if !repo.is_dir() {
                    continue;
                }
                if let Some(commit) = causing_commit(&repo, &row.file_path) {
                    row.commit = Some(commit);
                }
            }
            if rows.is_empty() {
                out!("no symbol anchors for {}", short_id(memory_id));
            }
            print_rows(&rows, true);
        }
        super::AnchorCommand::Status { memory_id } => {
            let db = runtime.block_on(Db::open(&db_path))?;
            let rows = if let Some(memory_id) = memory_id {
                let memory_id = runtime.block_on(db.resolve_memory_id(memory_id))?;
                runtime.block_on(db.symbol_anchor_status(memory_id))?
            } else {
                runtime.block_on(db.all_symbol_anchor_status())?
            };
            print_rows(&rows, false);
        }
        super::AnchorCommand::Backfill => {
            let db = runtime.block_on(Db::open(&db_path))?;
            let moved = runtime.block_on(db.backfill_file_anchors())?;
            out!("resolved {moved} legacy file anchor(s)");
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// An old path may already be gone from disk when its symbol moves.
fn normalized_gone_file(root: &std::path::Path, file: &str) -> CliResult<String> {
    let path = std::path::Path::new(file);
    if path.is_absolute() {
        let root = root.canonicalize().map_err(|_| {
            CliError::Usage(format!("{} does not exist", root.display()))
        })?;
        let parent = path.parent().unwrap_or(path);
        let parent = parent.canonicalize().map_err(|_| {
            CliError::Usage(format!("{file} does not exist in {}", root.display()))
        })?;
        let candidate = parent.join(path.file_name().unwrap_or_default());
        return saispace_core::db::memory_anchors::relative_posix(&root, &candidate)
            .ok_or_else(|| CliError::Usage(format!("{file} is outside {}", root.display())));
    }
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            std::path::Component::Normal(part) => parts.push(part.to_string_lossy()),
            std::path::Component::CurDir => {}
            _ => {
                return Err(CliError::Usage(format!(
                    "{file} is outside {}",
                    root.display()
                )));
            }
        }
    }
    if parts.is_empty() {
        return Err(CliError::Usage(format!("{file} is outside {}", root.display())));
    }
    Ok(parts.join("/"))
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

fn causing_commit(root: &std::path::Path, file: &str) -> Option<String> {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(root)
        .args(["log", "-1", "--format=%H", "--", file])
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
