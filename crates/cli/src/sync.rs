//! `sai sync export|import` (share project knowledge through git) and
//! `sai export obsidian` (Markdown vault built from the memory graph).

use crate::memory::current_project;
use crate::{CliError, CliResult};
use clap::Subcommand;
use saispace_core::db::sync::sync_dir;
use saispace_core::models::{MemoryScope, Project};
use saispace_core::{Db, default_db_path};
use std::path::PathBuf;

#[derive(Subcommand)]
pub enum SyncCommand {
    #[command(
        about = "Write project memories (not personal or global ones), links, triggers and rules to .saispace/sync/"
    )]
    Export,
    #[command(about = "Merge .saispace/sync/ into your database (idempotent; newest wins)")]
    Import,
    #[command(about = "Write the project's curated memories as deterministic JSONL (for git)")]
    #[command(name = "jsonl")]
    Jsonl {
        #[arg(help = "File to write (default .saispace/memories.jsonl)", long)]
        out: Option<PathBuf>,
        #[arg(help = "Include notes and session summaries", long)]
        all: bool,
    },
    #[command(about = "Merge a JSONL file into the project (idempotent; newest wins)")]
    #[command(name = "import-jsonl")]
    ImportJsonl {
        #[arg(help = "File to read (default .saispace/memories.jsonl)", long)]
        path: Option<PathBuf>,
        #[arg(help = "Report what would change without writing", long)]
        dry_run: bool,
    },
}

#[derive(Subcommand)]
pub enum ExportCommand {
    #[command(about = "Export memories as Obsidian notes with graph [[links]]")]
    Obsidian {
        #[arg(help = "Target folder (e.g. your vault)", long)]
        out: PathBuf,
        #[arg(help = "Every memory, not only project and global ones", long)]
        all: bool,
    },
}

fn block_on<T>(fut: impl std::future::Future<Output = CliResult<T>>) -> CliResult<T> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(fut)
}

async fn project(db: &Db, register: bool) -> CliResult<Project> {
    // `.saispace/sync/` is meant to be imported on a fresh clone, where the
    // database does not know the project yet: register it on first use. A dry
    // run promises not to write, so it never registers.
    current_project(db, register).await?.ok_or_else(|| {
        CliError::Usage("this folder is not a registered project: run `sai init`".to_string())
    })
}

/// # Errors
///
/// Returns an error if the project cannot be resolved or a file fails.
pub fn sync(cmd: &SyncCommand) -> CliResult<()> {
    block_on(async {
        let db = Db::open(&default_db_path()?).await?;
        let dry_run = matches!(cmd, SyncCommand::ImportJsonl { dry_run: true, .. });
        let project = project(&db, !dry_run).await?;
        let dir = sync_dir(&project);
        match cmd {
            SyncCommand::Export => {
                let c = db.sync_export(&project, &dir).await?;
                crate::out!(
                    "{}: {} memories, {} links, {} triggers, {} rules. Commit the folder.",
                    dir.display(),
                    c.memories,
                    c.links,
                    c.triggers,
                    c.tech_rules
                );
            }
            SyncCommand::Jsonl { out, all } => {
                let text = db.memory_jsonl(project.id, *all).await?;
                let target = out
                    .clone()
                    .unwrap_or_else(|| saispace_core::db::memory_jsonl::jsonl_path(&project));
                let lines = text.lines().count();
                let changed = saispace_core::db::memory_jsonl::write_if_changed(&target, &text)?;
                crate::out!(
                    "{} · {} memories{}",
                    target.display(),
                    lines,
                    if changed { "" } else { " · unchanged" }
                );
            }
            SyncCommand::ImportJsonl { path, dry_run } => {
                let source = path
                    .clone()
                    .unwrap_or_else(|| saispace_core::db::memory_jsonl::jsonl_path(&project));
                let text = std::fs::read_to_string(&source).map_err(|err| {
                    CliError::Usage(format!("cannot read {}: {err}", source.display()))
                })?;
                let report = db
                    .import_memory_jsonl(project.id, &project.name, &text, *dry_run)
                    .await?;
                if *dry_run {
                    crate::out!(
                        "would add {} and update {} ({} unchanged) from {}",
                        report.added,
                        report.updated,
                        report.skipped,
                        source.display()
                    );
                    return Ok(());
                }
                crate::out!(
                    "{} added, {} updated, {} unchanged",
                    report.added,
                    report.updated,
                    report.skipped
                );
            }
            SyncCommand::Import => {
                if !dir.is_dir() {
                    return Err(CliError::Usage(format!(
                        "{} does not exist: git pull or run sai sync export",
                        dir.display()
                    )));
                }
                let r = db.sync_import(&project, &dir).await?;
                crate::out!(
                    "{} new, {} updated, {} unchanged; {} links, {} triggers, {} rules",
                    r.added,
                    r.updated,
                    r.unchanged,
                    r.links,
                    r.triggers,
                    r.tech_rules
                );
            }
        }
        Ok(())
    })
}

/// # Errors
///
/// Returns an error if the memories cannot be read or the notes written.
pub fn export(cmd: &ExportCommand) -> CliResult<()> {
    let ExportCommand::Obsidian { out, all } = cmd;
    block_on(async {
        let db = Db::open(&default_db_path()?).await?;
        let scope = if *all {
            MemoryScope::All
        } else {
            MemoryScope::for_project(current_project(&db, false).await?.map(|p| p.id))
        };
        let n = db.export_obsidian(scope, out).await?;
        crate::out!("{n} notes in {}", out.display());
        Ok(())
    })
}
