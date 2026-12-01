use crate::error::{CoreError, CoreResult};
use std::path::{Path, PathBuf};

/// # Errors
///
/// Returns an error if no explicit path is configured and the platform's data
/// folder cannot be resolved (no `APPDATA` on Windows, no `HOME` elsewhere).
pub fn default_db_path() -> CoreResult<PathBuf> {
    if let Some(value) = std::env::var_os("SAISPACE_DB_PATH").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(value));
    }
    Ok(data_dir()?.join("saispace.db"))
}

/// saispace's data folder for this platform. A database written by an older
/// build at `~/.local/share/saispace` keeps being used, so an upgrade never
/// starts from an empty one.
fn data_dir() -> CoreResult<PathBuf> {
    let home = || {
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| CoreError::Validation("HOME is not set".to_string()))
    };
    let dir = if cfg!(windows) {
        match env_dir("APPDATA") {
            Some(appdata) => appdata.join("saispace"),
            None => home()?.join("AppData/Roaming/saispace"),
        }
    } else if cfg!(target_os = "macos") {
        home()?.join("Library/Application Support/saispace")
    } else {
        env_dir("XDG_DATA_HOME")
            .map_or_else(|| home().map(|h| h.join(".local/share")), Ok)?
            .join("saispace")
    };
    // A database from the old layout wins over an empty new folder, but an
    // unreadable one in the new folder is an error, not "absent".
    match std::fs::metadata(dir.join("saispace.db")) {
        Ok(_) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            if let Ok(home) = home() {
                let legacy = home.join(".local/share/saispace");
                if std::fs::metadata(legacy.join("saispace.db")).is_ok_and(|m| m.is_file()) {
                    return Ok(legacy);
                }
            }
        }
        Err(err) => {
            return Err(CoreError::Validation(format!(
                "cannot inspect {}: {err}",
                dir.join("saispace.db").display()
            )));
        }
    }
    Ok(dir)
}

fn env_dir(var: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

#[must_use]
pub fn vault_key_path_for(db_path: &Path) -> PathBuf {
    if let Some(value) = std::env::var_os("SAISPACE_VAULT_KEY_PATH").filter(|v| !v.is_empty()) {
        return PathBuf::from(value);
    }
    db_path.with_file_name("vault.key")
}

#[must_use]
pub fn kpi_events_path_for(db_path: &Path) -> PathBuf {
    db_path.with_file_name("kpi-events.jsonl")
}

#[must_use]
pub fn detect_agent_name(fallback: &str) -> String {
    let var = |key: &str| std::env::var(key).ok().filter(|v| !v.trim().is_empty());
    if let Some(name) = var("SAISPACE_AGENT_NAME") {
        return name.trim().to_string();
    }
    if var("CLAUDECODE").is_some() {
        return "claude".to_string();
    }
    if var("OPENCODE").is_some() || var("OPENCODE_BIN_PATH").is_some() {
        return "opencode".to_string();
    }
    if var("GEMINI_CLI").is_some() {
        return "gemini".to_string();
    }
    fallback.to_string()
}

/// Normalized key used to match project names written by different tools:
/// `"ONIX GESTORIA"`, `"onix-gestoria"` and `"onix_gestoria"` all map to `"onixgestoria"`.
#[must_use]
pub fn project_key(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The directory that identifies the project containing `path`: the nearest
/// ancestor with a `.git` entry, or `path` itself when there is none.
#[must_use]
pub fn detect_project_root(path: &Path) -> PathBuf {
    path.ancestors()
        .find(|dir| dir.join(".git").exists())
        .unwrap_or(path)
        .to_path_buf()
}

/// Main checkout of a linked git worktree: its `.git` is a file pointing at
/// `<main>/.git/worktrees/<name>`. Submodules (`.git/modules/…`) are not
/// worktrees and return `None`.
fn main_checkout_of(worktree: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(worktree.join(".git")).ok()?;
    let gitdir = PathBuf::from(text.strip_prefix("gitdir:")?.trim());
    let gitdir = if gitdir.is_absolute() {
        gitdir
    } else {
        worktree.join(gitdir)
    };
    let worktrees = gitdir.parent()?;
    if worktrees.file_name()? != "worktrees" {
        return None;
    }
    let dot_git = worktrees.parent()?;
    (dot_git.file_name()? == ".git").then(|| dot_git.parent().map(Path::to_path_buf))?
}

/// `path` seen from the main checkout when it lives in a linked git worktree
/// (agents such as T3 Code or Codex work in throwaway worktrees), so a
/// worktree resolves to the project of its repository instead of a new one.
#[must_use]
pub fn canonical_project_path(path: &Path) -> PathBuf {
    let root = detect_project_root(path);
    match main_checkout_of(&root) {
        Some(main) => main.join(path.strip_prefix(&root).unwrap_or(Path::new(""))),
        None => path.to_path_buf(),
    }
}

/// Whether `root` may be registered automatically as a project. Rejects the
/// filesystem root, `home` and its ancestors, and direct children of `home`
/// (such as `~/Dev`), which usually hold many projects.
#[must_use]
pub fn is_auto_project_root(root: &Path, home: Option<&Path>) -> bool {
    if root.parent().is_none() {
        return false;
    }
    let Some(home) = home else {
        return true;
    };
    if home.starts_with(root) {
        return false;
    }
    match root.strip_prefix(home) {
        Ok(rest) => rest.components().count() >= 2,
        Err(_) => true,
    }
}

/// File that pins a folder to a project: `project = "name"`. Written by
/// `sai init`; commit it so every clone resolves to the same project name.
pub const PROJECT_MARKER: &str = ".saispace.toml";

/// The nearest ancestor of `path` holding [`PROJECT_MARKER`], with the
/// project name it declares (the folder name when `project` is missing).
#[must_use]
pub fn find_project_marker(path: &Path) -> Option<(PathBuf, String)> {
    let dir = path
        .ancestors()
        .find(|d| d.join(PROJECT_MARKER).is_file())?;
    let text = std::fs::read_to_string(dir.join(PROJECT_MARKER)).ok()?;
    let declared = text
        .parse::<toml::Table>()
        .ok()
        .and_then(|t| t.get("project")?.as_str().map(str::trim).map(String::from))
        .filter(|n| !n.is_empty());
    let name = declared.or_else(|| dir.file_name().map(|n| n.to_string_lossy().into_owned()))?;
    Some((dir.to_path_buf(), name))
}
