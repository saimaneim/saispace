//! Real-history corpus. Ignored by default because it needs a local clone.
//!
//! ```sh
//! SAI_REAL_REPO=/path/to/repo cargo test -p saispace-core \
//!   --test anchor_corpus_real_history -- --ignored --exact \
//!   anchor_corpus_real_history --nocapture
//! ```
//!
//! The cosmetic walk chooses its own commit range and runs on its own:
//!
//! ```sh
//! SAI_REAL_REPO=/path/to/repo cargo test -p saispace-core \
//!   --test anchor_corpus_real_history -- --ignored --exact \
//!   anchor_corpus_real_cosmetic_history --nocapture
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

/// Whether the index walker would skip this path: sampling a file that never
/// enters the index makes its symbols unanchorable.
fn index_ignores(repo: &Path, file: &str) -> bool {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(repo)
        .args(["check-ignore", "--no-index", "-q", "--", file])
        .env("GIT_TERMINAL_PROMPT", "0");
    for var in saispace_core::git_history::REPO_ENV_VARS {
        command.env_remove(var);
    }
    command.status().is_ok_and(|status| status.success())
}

/// Shallow clone next to the test's temp files. `depth` bounds the history
/// that the corpus may walk.
fn clone_repo(source: &std::ffi::OsStr, depth: usize) -> (tempfile::TempDir, PathBuf) {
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
            &depth.to_string(),
        ])
        .arg(source)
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
    (temp, repo)
}

/// What reading one file at the current revision produced.
enum CheckedOut {
    Symbols(Vec<ParsedSymbol>),
    /// The file is confirmed gone, which is an orphaned verdict.
    Missing,
    /// Unreadable or unparseable: neither fresh nor absent can be proven.
    Unreadable,
}

/// Symbols of one file as it is checked out right now.
fn parse_checked_out(repo: &Path, file: &str) -> CheckedOut {
    let bytes = match saispace_core::db::memory_anchors::read_anchor_file_path(repo, file) {
        saispace_core::db::memory_anchors::AnchorFile::Bytes(bytes) => bytes,
        saispace_core::db::memory_anchors::AnchorFile::Missing => return CheckedOut::Missing,
        saispace_core::db::memory_anchors::AnchorFile::Unreadable => return CheckedOut::Unreadable,
    };
    let Some(source) = saispace_core::anchor::decode_source(file, &bytes) else {
        return CheckedOut::Unreadable;
    };
    let Some(lang) = Lang::from_path(Path::new(file)) else {
        return CheckedOut::Unreadable;
    };
    match saispace_core::anchor::parse_file_checked(file, &source, lang) {
        Ok((symbols, false)) => CheckedOut::Symbols(symbols),
        Ok((_, true)) | Err(_) => CheckedOut::Unreadable,
    }
}

fn key(file: &str, symbol: &ParsedSymbol) -> (String, String, String) {
    (
        file.to_string(),
        symbol.qualified_name.clone(),
        symbol.kind.clone(),
    )
}

/// Sorted identity of every declaration: duplicate names must pair up
/// one-to-one, so `[A, A]` and `[A, B]` are not the same file.
fn symbol_signature(symbols: &[ParsedSymbol]) -> Vec<(String, String, String, String)> {
    let mut signature: Vec<(String, String, String, String)> = symbols
        .iter()
        .map(|symbol| {
            (
                symbol.qualified_name.clone(),
                symbol.kind.clone(),
                symbol.body_hash.clone(),
                symbol.signature_hash.clone(),
            )
        })
        .collect();
    signature.sort();
    signature
}

#[tokio::test]
#[ignore = "set SAI_REAL_REPO to a local git repository with at least 20 commits"]
#[allow(clippy::too_many_lines)]
async fn anchor_corpus_real_history() {
    let source = std::env::var_os("SAI_REAL_REPO")
        .expect("SAI_REAL_REPO must point to a local git repository with at least 20 commits");
    let (_temp, repo) = clone_repo(&source, 5);

    let original = git(&repo, &["rev-parse", "HEAD"]).trim().to_string();
    let diff = git_bytes(&repo, &["diff", "--name-only", "-z", "HEAD~1", "HEAD"]);
    let changed: Vec<String> = diff
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .filter_map(|path| std::str::from_utf8(path).ok())
        .filter(|path| Lang::from_path(Path::new(path)).is_some())
        .filter(|path| !index_ignores(&repo, path))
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
        // The index runs at this commit: a path ignored here is not sampled.
        if index_ignores(&repo, file) {
            continue;
        }
        let saispace_core::db::memory_anchors::AnchorFile::Bytes(bytes) =
            saispace_core::db::memory_anchors::read_anchor_file_path(&repo, file)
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
            panic!("eligible symbol {qualified} in {file} was not indexed");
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
        let bytes = match saispace_core::db::memory_anchors::read_anchor_file_path(&repo, file) {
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

/// Same real clone, walked commit by commit: a change that leaves every
/// symbol's hashes intact (comments, whitespace, imports) must keep its
/// anchors `fresh`. The synthetic corpus has to declare those changes; here
/// they are found in real history instead.
#[tokio::test]
#[ignore = "set SAI_REAL_REPO to a local git repository with at least 20 commits"]
#[allow(clippy::too_many_lines)]
async fn anchor_corpus_real_cosmetic_history() {
    let source = std::env::var_os("SAI_REAL_REPO")
        .expect("SAI_REAL_REPO must point to a local git repository with at least 20 commits");
    let (_temp, repo) = clone_repo(&source, 25);

    let mut revs: Vec<String> = git(
        &repo,
        &[
            "rev-list",
            "--first-parent",
            "--reverse",
            "--max-count=20",
            "HEAD",
        ],
    )
    .lines()
    .map(str::to_string)
    .collect();
    assert!(
        revs.len() >= 3,
        "real-history corpus: the clone needs at least 3 commits, got {}",
        revs.len()
    );
    let base = revs.remove(0);

    // Walk each step so a file changed and later reverted is still sampled:
    // the endpoint diff alone would omit it. The ten-file sample is chosen
    // below, after checking which paths have symbols at the base commit.
    let mut revs_with_base = vec![base.clone()];
    revs_with_base.extend(revs.iter().cloned());
    let mut files: Vec<String> = Vec::new();
    for pair in revs_with_base.windows(2) {
        let diff = git_bytes(&repo, &["diff", "--name-only", "-z", &pair[0], &pair[1]]);
        for path in diff.split(|byte| *byte == 0) {
            let Ok(path) = std::str::from_utf8(path) else {
                continue;
            };
            if path.is_empty()
                || Lang::from_path(Path::new(path)).is_none()
                || files.iter().any(|seen| seen == path)
            {
                continue;
            }
            files.push(path.to_string());
        }
    }
    assert!(
        !files.is_empty(),
        "real-history corpus: the range changes no supported file"
    );

    git(&repo, &["checkout", "--quiet", &base]);
    let db = Db::connect_in_memory().await.expect("db");
    db.migrate().await.expect("migrate");
    index_repo(&db, &repo, true).await.expect("index base");
    let repo_root = saispace_core::db::memory_anchors::root_key(&repo);

    // Only paths that define a symbol at the base commit can supply an anchor.
    files.retain(
        |file| matches!(parse_checked_out(&repo, file), CheckedOut::Symbols(s) if !s.is_empty()),
    );
    files.truncate(10);
    assert!(
        !files.is_empty(),
        "real-history corpus: no changed file defines a symbol at the base commit"
    );

    // (file, qualified name, kind, memory, body hash at the base commit)
    let mut anchors: Vec<(String, String, String, uuid::Uuid, String)> = Vec::new();
    let mut previous: HashMap<String, Vec<ParsedSymbol>> = HashMap::new();
    for (index, file) in files.iter().enumerate() {
        let CheckedOut::Symbols(symbols) = parse_checked_out(&repo, file) else {
            continue;
        };
        // A file can define the same qualified name and kind twice; the index
        // keeps the last one, so anchor that declaration, as the verdict will
        // compare it.
        let mut retained: HashMap<(String, String), &ParsedSymbol> = HashMap::new();
        for symbol in &symbols {
            retained.insert((symbol.qualified_name.clone(), symbol.kind.clone()), symbol);
        }
        // Deterministic order: the cap must not pick a different sample on the
        // same history.
        let mut retained: Vec<&ParsedSymbol> = retained.into_values().collect();
        retained.sort_by(|a, b| {
            a.qualified_name
                .cmp(&b.qualified_name)
                .then_with(|| a.kind.cmp(&b.kind))
        });
        // Every sampled file keeps at least one anchor even when earlier files
        // reach the global cap, or a later cosmetic edit would go unchecked.
        let remaining = files.len() - index;
        let budget = (120usize.saturating_sub(anchors.len()) / remaining).max(1);
        let mut taken = 0usize;
        for symbol in retained {
            if taken >= budget {
                break;
            }
            let memory = db
                .save_memory(SaveMemoryInput {
                    project_id: None,
                    project_name: None,
                    kind: saispace_core::MemoryKind::Note,
                    title: format!("cosmetic {} in {file}", symbol.qualified_name),
                    content: format!("real history symbol {} in {file}", symbol.qualified_name),
                    topic_key: None,
                })
                .await
                .expect("memory");
            let symbol_id: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM symbols
                 WHERE repo_root = ?1 AND file_path = ?2 AND qualified_name = ?3 AND kind = ?4",
            )
            .bind(&repo_root)
            .bind(file)
            .bind(&symbol.qualified_name)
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
            anchors.push((
                file.clone(),
                symbol.qualified_name.clone(),
                symbol.kind.clone(),
                memory.id,
                symbol.body_hash.clone(),
            ));
            taken += 1;
        }
        previous.insert(file.clone(), symbols);
    }
    assert!(
        !anchors.is_empty(),
        "real-history corpus: no anchor created"
    );

    let mut checked = 0usize;
    let mut mismatches = 0usize;
    let mut false_positives = 0usize;
    let mut cosmetic_files = 0usize;
    let mut cosmetic_anchors = 0usize;
    // Verdicts of the previous commit: a cosmetic change must not turn a fresh
    // anchor stale, and an anchor that was already stale stays out of scope.
    let mut was_fresh: HashMap<(String, String, String), bool> = HashMap::new();
    for (file, qualified, kind, memory, _) in &anchors {
        let rows = db.symbol_anchor_status(*memory).await.expect("status");
        let fresh = rows.first().is_some_and(|row| row.verdict == "fresh");
        was_fresh.insert((file.clone(), qualified.clone(), kind.clone()), fresh);
    }
    let mut before = base.clone();
    for rev in &revs {
        git(&repo, &["checkout", "--quiet", rev]);
        index_repo(&db, &repo, false).await.expect("index rev");
        let mut current: HashMap<String, Vec<ParsedSymbol>> = HashMap::new();
        let mut missing: std::collections::HashSet<String> = std::collections::HashSet::new();
        for file in &files {
            match parse_checked_out(&repo, file) {
                CheckedOut::Symbols(symbols) => {
                    current.insert(file.clone(), symbols);
                }
                CheckedOut::Missing => {
                    missing.insert(file.clone());
                }
                CheckedOut::Unreadable => {}
            }
        }
        let changed: std::collections::HashSet<String> =
            git_bytes(&repo, &["diff", "--name-only", "-z", &before, rev])
                .split(|byte| *byte == 0)
                .filter_map(|path| std::str::from_utf8(path).ok())
                .map(str::to_string)
                .collect();

        let mut verdicts: HashMap<(String, String, String), String> = HashMap::new();
        for (file, qualified, kind, memory, old_body) in &anchors {
            let expected = match current.get(file) {
                Some(symbols) => match symbols
                    .iter()
                    .rev()
                    .find(|symbol| symbol.qualified_name == *qualified && symbol.kind == *kind)
                {
                    None => "orphaned",
                    Some(symbol) if symbol.body_hash == *old_body => "fresh",
                    Some(_) => "stale",
                },
                // A confirmed deletion is orphaned; an unreadable source is
                // stale because its content cannot be proven.
                None if missing.contains(file) => "orphaned",
                None => "stale",
            };
            let rows = db.symbol_anchor_status(*memory).await.expect("status");
            let got = rows
                .first()
                .map_or_else(|| "missing".to_string(), |row| row.verdict.clone());
            checked += 1;
            if expected == "fresh" && got != "fresh" {
                false_positives += 1;
            }
            if expected != got {
                mismatches += 1;
                println!("{rev} | {file} | {qualified} | {expected} | {got}");
            }
            verdicts.insert((file.clone(), qualified.clone(), kind.clone()), got);
        }

        // A commit is cosmetic for a file when its bytes changed and every
        // symbol kept both hashes: no anchor in that file may read stale.
        for file in &files {
            if !changed.contains(file) {
                continue;
            }
            let (Some(before_symbols), Some(after_symbols)) =
                (previous.get(file), current.get(file))
            else {
                continue;
            };
            let cosmetic = symbol_signature(before_symbols) == symbol_signature(after_symbols);
            if !cosmetic {
                continue;
            }
            cosmetic_files += 1;
            for (anchor_file, qualified, kind, _, _) in &anchors {
                if anchor_file != file {
                    continue;
                }
                let key = (anchor_file.clone(), qualified.clone(), kind.clone());
                if !was_fresh.get(&key).copied().unwrap_or(false) {
                    continue;
                }
                cosmetic_anchors += 1;
                let got = verdicts
                    .get(&key)
                    .cloned()
                    .unwrap_or_else(|| "missing".to_string());
                assert_eq!(
                    got, "fresh",
                    "cosmetic change in {file} at {rev} must keep {qualified} fresh"
                );
            }
        }
        previous = current;
        was_fresh = verdicts
            .iter()
            .map(|(key, verdict)| (key.clone(), verdict == "fresh"))
            .collect();
        before.clone_from(rev);
    }

    assert_eq!(
        mismatches, 0,
        "the database verdict must match a fresh parse of the same file"
    );
    assert!(checked > 0, "no anchors compared");
    assert!(
        cosmetic_anchors > 0,
        "no previously fresh anchor crossed a cosmetic edit: choose another range"
    );
    println!(
        "commits={} cosmetic_file_commits={cosmetic_files} cosmetic_anchors={cosmetic_anchors} \
         checked={checked} false_positives={false_positives}",
        revs.len() + 1
    );
}
