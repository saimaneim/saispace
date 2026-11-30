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
    newer_release().await
}

async fn newer_release() -> CommandResult<Option<String>> {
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

/// Installs the latest release, when it is newer than this build, with its
/// own `install.sh` into this app's folder:
/// every binary (sai, saispace-mcp, the app) is swapped in place, so a run
/// that stopped half way is finished by the next one. The launcher is left
/// untouched and the app restarts afterwards.
///
/// # Errors
///
/// Returns an error on Windows, when no newer release exists or if the install fails.
#[tauri::command]
pub async fn install_update(app: tauri::AppHandle) -> CommandResult<()> {
    if UPDATING.swap(true, Ordering::SeqCst) {
        return Err(CoreError::Validation("an update is already in progress".to_string()).into());
    }
    let result = match newer_release().await {
        Ok(Some(tag)) => run_installer(&tag).await,
        Ok(None) => {
            Err(CoreError::Validation("you already have the latest version".to_string()).into())
        }
        Err(err) => Err(err),
    };
    UPDATING.store(false, Ordering::SeqCst);
    result?;
    app.restart();
}

/// One install at a time, so two desktop runs do not race on the bin folder.
static UPDATING: AtomicBool = AtomicBool::new(false);

fn is_release_tag(tag: &str) -> bool {
    tag.strip_prefix('v').is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .split('.')
                .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
    })
}

fn desktop_binary_name(exe: &std::path::Path) -> Result<&'static str, CoreError> {
    match exe.file_name().and_then(|name| name.to_str()) {
        Some("saispace") => Ok("saispace"),
        Some("saispace-desktop") => Ok("saispace-desktop"),
        Some(other) => Err(CoreError::Validation(format!(
            "self-update expects binary `saispace` or `saispace-desktop`, got `{other}`"
        ))),
        None => Err(CoreError::Validation(
            "cannot determine the app executable name".to_string(),
        )),
    }
}

async fn run_installer(tag: &str) -> CommandResult<()> {
    if cfg!(windows) {
        return Err(CoreError::Validation(format!(
            "on Windows download {tag} from https://github.com/{REPO}/releases/latest"
        ))
        .into());
    }
    if !is_release_tag(tag) {
        return Err(CoreError::Validation(format!("invalid release tag: {tag}")).into());
    }
    let exe = std::env::current_exe()?;
    let desktop_bin = desktop_binary_name(&exe)?;
    let bin_dir = exe
        .parent()
        .map(std::path::Path::to_path_buf)
        .ok_or_else(|| {
            CoreError::Validation("cannot locate the app executable directory".to_string())
        })?;
    let script = format!("https://github.com/{REPO}/releases/download/{tag}/install.sh");
    let output = tokio::process::Command::new("sh")
        // Download first: a failed download must not reach `sh` as an empty,
        // successful script.
        .args([
            "-c",
            "set -e; f=$(mktemp); trap 'rm -f \"$f\"' EXIT; curl -fsSL --connect-timeout 10 --max-time 30 -o \"$f\" \"$0\"; sh \"$f\"",
            &script,
        ])
        .env("SAISPACE_VERSION", tag)
        .env("SAISPACE_BIN_DIR", &bin_dir)
        .env("SAISPACE_DESKTOP_BIN", desktop_bin)
        .output()
        .await?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(CoreError::Validation(message).into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{desktop_binary_name, is_newer, is_release_tag};
    use std::path::Path;

    #[test]
    fn resolves_supported_desktop_executable_names() {
        assert_eq!(
            desktop_binary_name(Path::new("/home/u/.local/bin/saispace")).ok(),
            Some("saispace")
        );
        assert_eq!(
            desktop_binary_name(Path::new("/tmp/saispace-desktop")).ok(),
            Some("saispace-desktop")
        );
        assert!(desktop_binary_name(Path::new("/tmp/custom-launcher")).is_err());
    }

    #[test]
    fn only_plain_release_tags_reach_the_installer() {
        assert!(is_release_tag("v0.1.10"));
        assert!(!is_release_tag("0.1.10"));
        assert!(!is_release_tag("v0.1.3; rm -rf ~"));
        assert!(!is_release_tag("v"));
    }

    #[test]
    fn compares_release_tags_numerically() {
        assert!(is_newer("v0.1.10", "0.1.9"));
        assert!(!is_newer("v0.1.3", "0.1.3"));
        assert!(!is_newer("v0.1.2", "0.1.3"));
        assert!(!is_newer("", "0.1.3"));
    }
}
