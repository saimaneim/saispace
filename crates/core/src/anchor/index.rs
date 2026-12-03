//! Incremental symbol indexing. Files are walked with `ignore` so `.gitignore`
//! is respected; parsing is skipped when the blob and parser version match.

use crate::anchor::{Lang, PARSER_VERSION, ParserCache};
use crate::db::Db;
use crate::db::memory_anchors::{changed_paths, head_commit};
use crate::db::symbol_anchors::{IndexReport, ParsedFile};
use crate::error::{CoreError, CoreResult};
use ignore::WalkBuilder;
use std::collections::{BTreeSet, HashMap};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

fn blob_shas(root: &Path, paths: &[String]) -> HashMap<String, String> {
    if paths.is_empty() {
        return HashMap::new();
    }
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(root)
        .args(["hash-object", "--stdin-paths"])
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    for var in crate::git_history::REPO_ENV_VARS {
        command.env_remove(var);
    }
    let Ok(mut child) = command.spawn() else {
        return HashMap::new();
    };
    let Some(mut stdin) = child.stdin.take() else {
        return HashMap::new();
    };
    let paths_owned = paths.to_vec();
    let writer = std::thread::spawn(move || {
        for path in paths_owned {
            let _ = writeln!(stdin, "{path}");
        }
    });
    let output = child.wait_with_output();
    let _ = writer.join();
    let Ok(output) = output else {
        return HashMap::new();
    };
    if !output.status.success() {
        return HashMap::new();
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .zip(paths.iter())
        .map(|(sha, path)| (path.clone(), sha.trim().to_string()))
        .collect()
}

fn supported_files(root: &Path) -> (Vec<(String, PathBuf)>, bool) {
    let mut files = Vec::new();
    let mut errors = false;
    for entry in WalkBuilder::new(root).build() {
        let Ok(entry) = entry else {
            errors = true;
            continue;
        };
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let path = entry.into_path();
        if Lang::from_path(&path).is_none() {
            continue;
        }
        files.push((relative(root, &path), path));
    }
    (files, errors)
}

/// Indexes a repository. `full` reparses every supported file; the default
/// only reparses files changed since the last indexed commit or without a
/// current parser version.
///
/// # Errors
///
/// Returns an error if a file cannot be read or a symbol cannot be persisted.
#[allow(clippy::too_many_lines)] // Linear pipeline: select, parse, persist, report.
pub async fn index_repo(db: &Db, root: &Path, full: bool) -> CoreResult<IndexReport> {
    let head = head_commit(root);
    let last = if full {
        None
    } else {
        db.last_symbol_commit().await?
    };
    let changed = if full {
        None
    } else {
        last.as_deref()
            .and_then(|commit| changed_paths(root, commit))
    };
    let meta: HashMap<String, (String, String)> = sqlx::query_as::<_, (String, String, String)>(
        "SELECT file_path, blob_sha, parser_version FROM symbol_parse_meta
             WHERE file_path <> ''",
    )
    .fetch_all(db.pool())
    .await?
    .into_iter()
    .map(|(path, blob, version)| (path, (blob, version)))
    .collect();

    let (files, walk_errors) = supported_files(root);
    let mut to_retire = Vec::new();
    let all_paths: Vec<String> = files.iter().map(|(relative, _)| relative.clone()).collect();
    let all_shas = blob_shas(root, &all_paths);
    let mut targets = Vec::new();
    for (relative, path) in &files {
        let current_blob = all_shas.get(relative).cloned().unwrap_or_default();
        let needs = full
            || changed
                .as_ref()
                .is_none_or(|paths| paths.contains(relative))
            || meta
                .get(relative)
                .is_none_or(|(blob, version)| version != PARSER_VERSION || blob != &current_blob);
        if needs {
            targets.push((relative.clone(), path.clone()));
        }
    }

    let mut report = IndexReport {
        files: files.len(),
        parsed: 0,
        skipped: files.len().saturating_sub(targets.len()),
        removed: 0,
        symbols: 0,
    };

    if !walk_errors {
        let current: BTreeSet<&str> = files
            .iter()
            .map(|(relative, _)| relative.as_str())
            .collect();
        let indexed: Vec<String> =
            sqlx::query_scalar("SELECT DISTINCT file_path FROM symbols WHERE removed_at IS NULL")
                .fetch_all(db.pool())
                .await?;
        to_retire.extend(
            indexed
                .into_iter()
                .filter(|path| !current.contains(path.as_str())),
        );
    }

    if let Some(paths) = &changed {
        for path in paths {
            let exists = root.join(path).is_file();
            if exists && Lang::from_path(Path::new(path)).is_some() {
                continue;
            }
            if !walk_errors {
                to_retire.push(path.clone());
            }
        }
    }

    let mut parsed_files = Vec::new();
    let mut parsers = ParserCache::default();
    for (relative, path) in targets {
        let source = std::fs::read_to_string(&path)
            .map_err(|err| CoreError::Validation(format!("cannot read {relative}: {err}")))?;
        let Some(lang) = Lang::from_path(&path) else {
            continue;
        };
        let blob = all_shas
            .get(&relative)
            .cloned()
            .unwrap_or_else(|| blake3::hash(source.as_bytes()).to_hex().to_string());
        if !full && meta.get(&relative) == Some(&(blob.clone(), PARSER_VERSION.to_string())) {
            report.skipped += 1;
            continue;
        }
        let symbols = parsers.parse(&relative, &source, lang)?;
        parsed_files.push(ParsedFile {
            file_path: relative,
            lang,
            symbols,
            blob_sha: blob,
        });
        report.parsed += 1;
    }

    let (removed, symbols) = db.index_files(&parsed_files, head.as_deref()).await?;
    report.removed += removed;
    report.symbols = symbols;
    for path in to_retire {
        report.removed += db.mark_file_symbols_removed(&path, head.as_deref()).await?;
    }
    if let Some(commit) = head {
        db.set_symbol_index_commit(&commit).await?;
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        let run = |args: &[&str]| {
            assert!(
                Command::new("git")
                    .args(args)
                    .current_dir(dir.path())
                    .env("GIT_AUTHOR_NAME", "test")
                    .env("GIT_AUTHOR_EMAIL", "test@example.com")
                    .env("GIT_COMMITTER_NAME", "test")
                    .env("GIT_COMMITTER_EMAIL", "test@example.com")
                    .status()
                    .expect("git")
                    .success()
            );
        };
        run(&["init", "-q"]);
        std::fs::write(dir.path().join("lib.rs"), "pub fn a() -> i32 { 1 }\n").expect("write");
        run(&["add", "."]);
        run(&["commit", "-qm", "first"]);
        dir
    }

    #[tokio::test]
    async fn incremental_skips_unchanged_files() {
        let dir = repo();
        let db = Db::connect_in_memory().await.expect("db");
        db.migrate().await.expect("migrate");
        let first = index_repo(&db, dir.path(), true).await.expect("full");
        assert_eq!(first.parsed, 1);
        assert_eq!(first.symbols, 1);

        let second = index_repo(&db, dir.path(), false)
            .await
            .expect("incremental");
        assert_eq!(second.parsed, 0);
        assert_eq!(second.skipped, 1);
    }
}
