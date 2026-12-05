//! Real-history corpus. Ignored by default because it needs a local clone.
//!
//! ```sh
//! SAI_REAL_REPO=/path/to/repo cargo test -p saispace-core \
//!   --test anchor_corpus_real_history -- --ignored --nocapture
//! ```

use saispace_core::anchor::{AnchorKind, Lang, ParsedSymbol, index_repo};
use saispace_core::{Db, SaveMemoryInput};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

fn git_bytes(repo: &Path, args: &[&str]) -> Vec<u8> {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(repo)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_AUTHOR_NAME", "test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com");
    for var in saispace_core::git_history::REPO_ENV_VARS {
        command.env_remove(var);
    }
    let out = command.output().expect("git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

fn git(repo: &Path, args: &[&str]) -> String {
    String::from_utf8_lossy(&git_bytes(repo, args)).into_owned()
}

fn key(file: &str, symbol: &ParsedSymbol) -> (String, String, String) {
    (
        file.to_string(),
        symbol.qualified_name.clone(),
        symbol.kind.clone(),
    )
}

#[tokio::test]
#[ignore = "set SAI_REAL_REPO to a local git repository with at least 20 commits"]
#[allow(clippy::too_many_lines)]
async fn anchor_corpus_real_history() {
    let source = std::env::var("SAI_REAL_REPO")
        .expect("SAI_REAL_REPO must point to a local git repository with at least 20 commits");
    let temp = tempfile::tempdir().expect("tempdir");
    let repo: PathBuf = temp.path().join("repo");
    let mut clone_command = Command::new("git");
    clone_command
        .args([
            "clone",
            "--quiet",
            "--no-hardlinks",
            "--no-local",
            "--depth",
            "5",
        ])
        .arg(&source)
        .arg(&repo);
    for var in saispace_core::git_history::REPO_ENV_VARS {
        clone_command.env_remove(var);
    }
    let clone = clone_command.output().expect("git clone");
    assert!(
        clone.status.success(),
        "git clone: {}",
        String::from_utf8_lossy(&clone.stderr)
    );

    let original = git(&repo, &["rev-parse", "HEAD"]).trim().to_string();
    let diff = git_bytes(&repo, &["diff", "--name-only", "-z", "HEAD~1", "HEAD"]);
    let changed: Vec<String> = diff
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .filter_map(|path| std::str::from_utf8(path).ok())
        .filter(|path| Lang::from_path(Path::new(path)).is_some())
        .take(20)
        .map(str::to_string)
        .collect();
    assert!(
        !changed.is_empty(),
        "real-history corpus: no supported files changed in HEAD"
    );

    git(&repo, &["checkout", "--quiet", "HEAD~1"]);
    let db = Db::connect_in_memory().await.expect("db");
    db.migrate().await.expect("migrate");
    index_repo(&db, &repo, true).await.expect("index old");
    let repo_root = saispace_core::db::memory_anchors::root_key(&repo);

    let mut old: HashMap<(String, String, String), ParsedSymbol> = HashMap::new();
    let mut eligible = Vec::new();
    for file in &changed {
        let saispace_core::db::memory_anchors::AnchorFile::Bytes(bytes) =
            saispace_core::db::memory_anchors::read_anchor_file(repo.to_str().expect("utf8"), file)
        else {
            continue;
        };
        let Some(source) = saispace_core::anchor::decode_source(file, &bytes) else {
            continue;
        };
        let lang = Lang::from_path(Path::new(file)).expect("lang");
        let (symbols, broken) =
            saispace_core::anchor::parse_file_checked(file, &source, lang).expect("parse old");
        if broken || symbols.is_empty() {
            continue;
        }
        for symbol in &symbols {
            old.insert(key(file, symbol), symbol.clone());
        }
        eligible.push(file.clone());
        if eligible.len() >= 20 {
            break;
        }
    }
    let changed = eligible;
    assert!(
        !changed.is_empty(),
        "real-history corpus: no anchorable files changed in HEAD"
    );

    let mut anchored = Vec::new();
    for ((file, qualified, _), symbol) in &old {
        let memory = db
            .save_memory(SaveMemoryInput {
                project_id: None,
                project_name: None,
                kind: saispace_core::MemoryKind::Note,
                title: format!("{qualified} in {file}"),
                content: format!("real history symbol {qualified}"),
                topic_key: None,
            })
            .await
            .expect("memory");
        // A trait and a function can share a name; include the kind.
        let symbol_id: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM symbols
             WHERE repo_root = ?1 AND file_path = ?2 AND qualified_name = ?3 AND kind = ?4",
        )
        .bind(&repo_root)
        .bind(file)
        .bind(qualified)
        .bind(&symbol.kind)
        .fetch_optional(db.pool())
        .await
        .expect("symbol");
        let Some(symbol_id) = symbol_id else {
            continue;
        };
        db.add_symbol_anchor(memory.id, symbol_id, AnchorKind::Body)
            .await
            .expect("anchor");
        anchored.push((memory.id, file.clone(), qualified.clone(), symbol.clone()));
    }

    git(&repo, &["checkout", "--quiet", &original]);
    index_repo(&db, &repo, false).await.expect("index new");
    let mut new: HashMap<(String, String, String), ParsedSymbol> = HashMap::new();
    let mut broken = std::collections::HashSet::new();
    for file in &changed {
        let bytes = match saispace_core::db::memory_anchors::read_anchor_file(
            repo.to_str().expect("utf8"),
            file,
        ) {
            saispace_core::db::memory_anchors::AnchorFile::Bytes(bytes) => bytes,
            // A confirmed deletion is expected to be orphaned, not stale.
            saispace_core::db::memory_anchors::AnchorFile::Missing => continue,
            saispace_core::db::memory_anchors::AnchorFile::Unreadable => {
                broken.insert(file.clone());
                continue;
            }
        };
        let Some(source) = saispace_core::anchor::decode_source(file, &bytes) else {
            broken.insert(file.clone());
            continue;
        };
        let lang = Lang::from_path(Path::new(file)).expect("lang");
        let (symbols, has_errors) =
            saispace_core::anchor::parse_file_checked(file, &source, lang).expect("parse new");
        if has_errors {
            broken.insert(file.clone());
            continue;
        }
        for symbol in symbols {
            new.insert(key(file, &symbol), symbol);
        }
    }

    let mut false_positives = 0usize;
    let mut mismatches = 0usize;
    let mut checked = 0usize;
    println!("file | symbol | expected_from_hashes | got");
    for (memory_id, file, qualified, old_symbol) in anchored {
        let expected = if broken.contains(&file) {
            "stale"
        } else {
            match new.get(&(file.clone(), qualified.clone(), old_symbol.kind.clone())) {
                None => "orphaned",
                Some(current) if current.body_hash == old_symbol.body_hash => "fresh",
                Some(_) => "stale",
            }
        };
        let rows = db.symbol_anchor_status(memory_id).await.expect("status");
        let got = rows
            .first()
            .map_or_else(|| "missing".to_string(), |row| row.verdict.clone());
        checked += 1;
        if expected == "fresh" && got != "fresh" {
            false_positives += 1;
        }
        if expected != got {
            mismatches += 1;
            println!("{file} | {qualified} | {expected} | {got}");
        }
    }
    assert_eq!(
        mismatches, 0,
        "the database verdict must match a fresh parse of the same file"
    );
    assert!(
        checked > 0,
        "no anchors compared: pick a HEAD that edits a file with symbols in its parent"
    );
    println!("checked={checked} false_positives={false_positives} false_negatives=not_labeled");
}
