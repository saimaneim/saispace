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
            let file = normalized_file(&root, &args.file)?;
            let _ = runtime.block_on(index_repo(&db, &root, false))?;
            if kind == AnchorKind::File {
                runtime.block_on(db.add_file_anchor(memory_id, &root, &file))?;
            } else {
                let Some(symbol_id) = runtime.block_on(db.symbol_id(&file, &args.symbol))? else {
                    return Err(CliError::Usage(format!(
                        "symbol '{}' not found in {}; run `sai anchor index` first",
                        args.symbol, file
                    )));
                };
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
            let anchors = runtime.block_on(db.memory_anchors(memory_id))?;
            for row in &mut rows {
                let anchored = anchors
                    .iter()
                    .find(|anchor| anchor.file_path == row.file_path)
                    .map(|anchor| std::path::PathBuf::from(&anchor.repo_root));
                let recorded_here = row
                    .commit
                    .as_deref()
                    .is_some_and(|commit| has_commit(&root, commit));
                let Some(repo) = anchored.or_else(|| recorded_here.then(|| root.clone())) else {
                    continue;
                };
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

fn has_commit(root: &std::path::Path, commit: &str) -> bool {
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
