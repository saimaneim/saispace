//! `sai capture git`: turns recent conventional commits into memories, with
//! their files anchored, so a later read can tell they moved. Opt-in only.

use crate::memory::current_project;
use crate::{CliError, CliResult};
use clap::Subcommand;
use saispace_core::Db;
use saispace_core::db::memory_anchors::repo_root;
use saispace_core::default_db_path;
use std::path::Path;

#[derive(Subcommand)]
pub enum CaptureCommand {
    #[command(
        about = "Turn recent fix/feat commits (with Decision:/Gotcha: trailers) into memories"
    )]
    Git {
        #[arg(help = "How many commits to read", long, default_value_t = 50)]
        limit: usize,
        #[arg(
            help = "Install a post-commit hook that runs `sai capture git --limit 1`",
            long
        )]
        install_hook: bool,
        #[arg(help = "JSON output", long)]
        json: bool,
    },
}

const HOOK: &str = "#!/bin/sh\n# saispace: one memory per commit, opt-in.\nsai capture git --limit 1 >/dev/null 2>&1 || true\n";

/// # Errors
///
/// Returns an error if the project cannot be resolved or the commits fail.
pub fn run(cmd: &CaptureCommand) -> CliResult<()> {
    let CaptureCommand::Git {
        limit,
        install_hook,
        json,
    } = cmd;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let db = Db::open(&default_db_path()?).await?;
        let project = current_project(&db, true)
            .await?
            .ok_or_else(|| CliError::Usage("run this inside the repository".to_string()))?;
        // The project is the main checkout even inside a linked worktree, but
        // the commits being made are the worktree's: read those.
        let cwd = std::env::current_dir()?;
        let root = repo_root(&cwd)
            .or_else(|| repo_root(Path::new(&project.path)))
            .ok_or_else(|| CliError::Usage(format!("{} is not a Git repository", project.path)))?;
        let report = db
            .capture_commits(&root, Some(project.id), Some(&project.name), *limit)
            .await?;
        if *install_hook {
            install_post_commit(&root, *json)?;
        }
        if *json {
            crate::out!("{}", serde_json::to_string_pretty(&report)?);
        } else {
            crate::out!(
                "{} commits read · {} memories saved · {} skipped",
                report.commits,
                report.saved,
                report.skipped
            );
        }
        Ok(())
    })
}

/// Writes `.git/hooks/post-commit` when it is free; never replaces a hook the
/// user already has.
fn install_post_commit(root: &Path, json: bool) -> CliResult<()> {
    // `git rev-parse --git-path` knows about worktrees and core.hooksPath.
    let relative = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "--git-path", "hooks/post-commit"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .filter(|path| !path.is_empty())
        .unwrap_or_else(|| ".git/hooks/post-commit".to_string());
    let hook = if Path::new(&relative).is_absolute() {
        std::path::PathBuf::from(&relative)
    } else {
        root.join(&relative)
    };
    if hook.exists() {
        if !json {
            crate::out!(
                "{}",
                crate::style::dim(format!(
                    "{} already exists: leaving it alone",
                    hook.display()
                ))
            );
        }
        return Ok(());
    }
    if let Some(parent) = hook.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&hook, HOOK)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mut perms = std::fs::metadata(&hook)?.permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&hook, perms)?;
    }
    if !json {
        crate::out!("hook installed in {}", hook.display());
    }
    Ok(())
}
