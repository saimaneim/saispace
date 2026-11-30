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

async fn project(db: &Db) -> CliResult<Project> {
    current_project(db, false).await?.ok_or_else(|| {
        CliError::Usage("this folder is not a registered project: run `sai init`".to_string())
    })
}

/// # Errors
///
/// Returns an error if the project cannot be resolved or a file fails.
pub fn sync(cmd: &SyncCommand) -> CliResult<()> {
    block_on(async {
        let db = Db::open(&default_db_path()?).await?;
        let project = project(&db).await?;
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
