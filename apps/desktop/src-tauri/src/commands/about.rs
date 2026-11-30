//! Settings → About: version, health checks and self-update.

use crate::error::{CommandError, CommandResult};
use saispace_core::CoreError;
use saispace_core::doctor::{self, Check};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const REPO: &str = "saimaneim/saispace";
pub const VERSION: &str = env!("SAI_VERSION");
const COMMIT: &str = env!("SAI_COMMIT");

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct About {
    version: String,
    commit: String,
    repository: String,
    platform: String,
    db_path: String,
    db_bytes: u64,
    checks: Vec<Check>,
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
}

/// # Errors
///
/// Returns an error if the database path cannot be resolved or read.
#[tauri::command]
pub async fn app_about() -> CommandResult<About> {
    let db_path = saispace_core::default_db_path()?;
    let home = home();
    let cwd = home.clone().unwrap_or_else(|| PathBuf::from("/"));
    let report = doctor::run(&db_path, VERSION, &cwd, home.as_deref(), false).await?;
    Ok(About {
        version: VERSION.to_string(),
        commit: COMMIT.to_string(),
        repository: format!("https://github.com/{REPO}"),
        platform: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        db_path: report.db_path,
        db_bytes: report.db_bytes + report.wal_bytes,
        checks: report.checks,
    })
}

/// The latest release tag when it is newer than this build, else `None`.
///
/// # Errors
///
/// Returns an error if GitHub cannot be reached.
#[tauri::command]
pub async fn available_update() -> CommandResult<Option<String>> {
    let release: serde_json::Value = reqwest::Client::builder()
        .user_agent("saispace-desktop")
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|e| CommandError::Connection(e.to_string()))?
        .get(format!(
            "https://api.github.com/repos/{REPO}/releases/latest"
        ))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| CommandError::Connection(e.to_string()))?
        .json()
        .await
        .map_err(|e| CommandError::Connection(e.to_string()))?;
    let tag = release["tag_name"].as_str().unwrap_or_default();
    Ok(is_newer(tag, VERSION).then(|| tag.to_string()))
}

fn parse(version: &str) -> Vec<u64> {
    version
        .trim_start_matches('v')
        .split('.')
        .map(|part| part.parse().unwrap_or(0))
        .collect()
}

fn is_newer(tag: &str, installed: &str) -> bool {
    !tag.is_empty() && parse(tag) > parse(installed)
}

/// Runs `sai update`, which swaps every binary in place (a running app keeps
/// working) and leaves the launcher untouched. The app restarts afterwards.
///
/// # Errors
///
/// Returns an error if `sai` is missing or the update fails.
#[tauri::command]
pub async fn install_update(app: tauri::AppHandle) -> CommandResult<()> {
    if UPDATING.swap(true, Ordering::SeqCst) {
        return Err(CoreError::Validation("ya hay una actualización en curso".to_string()).into());
    }
    let result = run_sai_update().await;
    UPDATING.store(false, Ordering::SeqCst);
    result?;
    app.restart();
}

/// One `sai update` at a time: `install.sh` stages each binary under a fixed
/// temporary name, so two runs would race on it.
static UPDATING: AtomicBool = AtomicBool::new(false);

async fn run_sai_update() -> CommandResult<()> {
    let sai = std::env::current_exe()
        .ok()
        .map(|exe| exe.with_file_name(format!("sai{}", std::env::consts::EXE_SUFFIX)))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from("sai"));
    let output = tokio::process::Command::new(sai)
        .arg("update")
        .output()
        .await
        .map_err(|e| CommandError::Connection(e.to_string()))?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(CoreError::Validation(message).into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::is_newer;

    #[test]
    fn compares_release_tags_numerically() {
        assert!(is_newer("v0.1.10", "0.1.9"));
        assert!(!is_newer("v0.1.3", "0.1.3"));
        assert!(!is_newer("v0.1.2", "0.1.3"));
        assert!(!is_newer("", "0.1.3"));
    }
}
