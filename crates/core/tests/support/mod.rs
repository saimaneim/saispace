#![allow(dead_code)]

//! Shared helpers for the symbol-anchor integration tests.

use saispace_core::Db;
use saispace_core::anchor::{AnchorKind, index_repo};
use saispace_core::db::symbol_anchors::AnchorStatus;
use std::path::{Path, PathBuf};
use std::process::Command;
use uuid::Uuid;

pub struct Repo {
    dir: tempfile::TempDir,
}

fn isolate_git(command: &mut Command) {
    for var in saispace_core::git_history::REPO_ENV_VARS {
        command.env_remove(var);
    }
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_CONFIG_") {
            command.env_remove(key);
        }
    }
}

impl Repo {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let run = |args: &[&str]| {
            let mut command = Command::new("git");
            command
                .args(args)
                .current_dir(dir.path())
                .env("GIT_AUTHOR_NAME", "test")
                .env("GIT_AUTHOR_EMAIL", "test@example.com")
                .env("GIT_COMMITTER_NAME", "test")
                .env("GIT_COMMITTER_EMAIL", "test@example.com");
            isolate_git(&mut command);
            assert!(command.status().expect("git").success());
        };
        run(&["init", "-q", "--template="]);
        // Paths stay native: a valid TMPDIR may not be UTF-8.
        let config = |key: &str, value: &std::ffi::OsStr| {
            let mut command = Command::new("git");
            command
                .args(["config", key])
                .arg(value)
                .current_dir(dir.path());
            isolate_git(&mut command);
            assert!(command.status().expect("git").success());
        };
        // A developer's global excludes must not hide fixture sources.
        let excludes = dir.path().join("no-excludes");
        std::fs::write(&excludes, "").expect("excludes");
        config("core.excludesFile", excludes.as_os_str());
        // Override global excludes for the files this fixture creates.
        std::fs::write(dir.path().join(".gitignore"), "!*/\n!*\n").expect("gitignore");
        let attributes = dir.path().join("no-attributes");
        std::fs::write(&attributes, "").expect("attributes");
        config("core.attributesFile", attributes.as_os_str());
        Self { dir }
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    pub fn write(&self, relative: &str, text: &str) {
        let path = self.path().join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("mkdir");
        }
        std::fs::write(path, text).expect("write");
    }

    pub fn remove(&self, relative: &str) {
        std::fs::remove_file(self.path().join(relative)).expect("remove");
    }

    pub fn commit(&self, message: &str) {
        let run = |args: &[&str]| {
            let mut command = Command::new("git");
            command
                .args([
                    "-c",
                    "core.hooksPath=.git/no-hooks",
                    "-c",
                    "core.autocrlf=false",
                    "-c",
                    "core.safecrlf=false",
                ])
                .args(args)
                .current_dir(self.path())
                .env("GIT_AUTHOR_NAME", "test")
                .env("GIT_AUTHOR_EMAIL", "test@example.com")
                .env("GIT_COMMITTER_NAME", "test")
                .env("GIT_COMMITTER_EMAIL", "test@example.com");
            isolate_git(&mut command);
            assert!(command.status().expect("git").success());
        };
        run(&["add", "-A"]);
        run(&["-c", "commit.gpgSign=false", "commit", "-qm", message]);
    }
}

pub async fn db() -> Db {
    let db = Db::connect_in_memory().await.expect("db");
    db.migrate().await.expect("migrate");
    db
}

pub async fn index(db: &Db, repo: &Repo, full: bool) {
    index_repo(db, repo.path(), full).await.expect("index");
}

pub async fn memory(db: &Db, title: &str, content: &str) -> Uuid {
    db.save_memory(saispace_core::SaveMemoryInput {
        project_id: None,
        project_name: None,
        kind: saispace_core::MemoryKind::Note,
        title: title.to_string(),
        content: content.to_string(),
        topic_key: None,
    })
    .await
    .expect("memory")
    .id
}

pub async fn anchor(
    db: &Db,
    repo: &Repo,
    memory_id: Uuid,
    file: &str,
    symbol: &str,
    kind: AnchorKind,
) -> i64 {
    let repo_root = saispace_core::db::memory_anchors::root_key(repo.path());
    let symbol_id = db
        .symbol_id(&repo_root, file, symbol)
        .await
        .expect("symbol query")
        .unwrap_or_else(|| panic!("symbol {symbol} in {file}"));
    db.add_symbol_anchor(memory_id, symbol_id, kind)
        .await
        .expect("anchor");
    symbol_id
}

pub async fn status(db: &Db, memory_id: Uuid) -> Vec<AnchorStatus> {
    db.symbol_anchor_status(memory_id).await.expect("status")
}

pub fn path(relative: &str) -> PathBuf {
    PathBuf::from(relative)
}
