//! Incremental symbol indexing. Files are walked with `ignore` so `.gitignore`
//! is respected; parsing is skipped when the blob and parser version match.

use crate::anchor::{Lang, PARSER_VERSION, parse_file};
use crate::db::Db;
use crate::db::memory_anchors::{changed_paths, git, head_commit};
use crate::db::symbol_anchors::IndexReport;
use crate::error::CoreResult;
use ignore::WalkBuilder;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

fn blob_sha(root: &Path, relative: &str) -> Option<String> {
    git(root, &["hash-object", "--", relative]).map(|out| out.trim().to_string())
}

fn supported_files(root: &Path) -> Vec<(String, PathBuf)> {
    let mut files = Vec::new();
    for entry in WalkBuilder::new(root).build().flatten() {
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let path = entry.into_path();
        if Lang::from_path(&path).is_none() {
            continue;
        }
        files.push((relative(root, &path), path));
    }
    files
}

/// Indexes a repository. `full` reparses every supported file; the default
/// only reparses files changed since the last indexed commit or without a
/// current parser version.
///
/// # Errors
///
/// Returns an error if a file cannot be read or a symbol cannot be persisted.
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
    let meta: HashMap<String, String> = sqlx::query_as::<_, (String, String, String)>(
        "SELECT file_path, blob_sha, parser_version FROM symbol_parse_meta
             WHERE file_path <> ''",
    )
    .fetch_all(db.pool())
    .await?
    .into_iter()
    .map(|(path, blob, version)| {
        (
            path,
            if version == PARSER_VERSION {
                blob
            } else {
                String::new()
            },
        )
    })
    .collect();

    let files = supported_files(root);
    let mut targets = Vec::new();
    for (relative, path) in &files {
        let needs = full
            || changed
                .as_ref()
                .is_none_or(|paths| paths.contains(relative))
            || !meta.contains_key(relative.as_str());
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

    if let Some(paths) = &changed {
        for path in paths {
            let exists = root.join(path).is_file();
            if exists && Lang::from_path(Path::new(path)).is_some() {
                continue;
            }
            report.removed += db.mark_file_symbols_removed(path, head.as_deref()).await?;
        }
    }

    for (relative, path) in targets {
        let Ok(source) = std::fs::read_to_string(&path) else {
            report.removed += db
                .mark_file_symbols_removed(&relative, head.as_deref())
                .await?;
            continue;
        };
        let Some(lang) = Lang::from_path(&path) else {
            continue;
        };
        let blob = blob_sha(root, &relative)
            .unwrap_or_else(|| blake3::hash(source.as_bytes()).to_hex().to_string());
        if !full && meta.get(&relative) == Some(&blob) {
            report.skipped += 1;
            continue;
        }
        let symbols = parse_file(&relative, &source, lang)?;
        report.removed += db
            .index_symbols(&relative, lang, head.as_deref(), &symbols)
            .await?;
        db.record_symbol_parse(
            &relative,
            &blob,
            PARSER_VERSION,
            &chrono::Utc::now().to_rfc3339(),
        )
        .await?;
        report.parsed += 1;
        report.symbols += symbols.len();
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
