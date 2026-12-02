//! `sai migrate`: apply embedded schema migrations, or show their SQL.

use crate::CliResult;
use saispace_core::db::migrations;
use saispace_core::{Db, default_db_path};
use std::process::ExitCode;

#[derive(clap::Args)]
pub struct MigrateArgs {
    #[arg(long, help = "Print the SQL without creating or changing the database")]
    pub dry_run: bool,
    #[arg(
        long,
        value_name = "VERSION",
        help = "Stop after this schema version (the numeric prefix of a migration)"
    )]
    pub to: Option<i64>,
}

fn runtime() -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
}

/// # Errors
///
/// Returns an error if the database cannot be opened or a migration fails.
pub fn run(args: &MigrateArgs) -> CliResult<ExitCode> {
    let path = default_db_path()?;
    let runtime = runtime()?;

    if args.dry_run {
        let (pending, adopted) = if path.exists() {
            let db = runtime.block_on(Db::open_read_only(&path))?;
            let state = runtime.block_on(db.migration_state())?;
            let adopted = if state.applied.is_empty() {
                state.legacy.len()
            } else {
                0
            };
            (runtime.block_on(db.pending_migrations(args.to))?, adopted)
        } else {
            (migrations::pending_initial(args.to)?, 0)
        };

        if adopted > 0 {
            out!("-- adopt {adopted} migration(s) already recorded by sqlx");
        }
        if pending.is_empty() {
            out!("no pending migrations in {}", path.display());
            return Ok(ExitCode::SUCCESS);
        }
        out!(
            "-- dry run: {} migration(s); {} is not modified",
            pending.len(),
            path.display()
        );
        for migration in pending {
            out!("-- {} {}", migration.version, migration.description);
            out!("{}", migration.sql.trim_end());
        }
        return Ok(ExitCode::SUCCESS);
    }

    let (_, report) = runtime.block_on(Db::open_with_report(&path, args.to))?;
    if report.adopted > 0 {
        out!(
            "adopted {} migration(s) already recorded by sqlx",
            report.adopted
        );
    }
    if report.applied.is_empty() {
        out!(
            "schema is up to date at {} in {}",
            report.current,
            path.display()
        );
    } else {
        out!(
            "applied {} migration(s); schema is now {} in {}",
            report.applied.len(),
            report.current,
            path.display()
        );
    }
    Ok(ExitCode::SUCCESS)
}
