//! Incremental symbol indexing. Files are walked with `ignore` so `.gitignore`
//! is respected; parsing is skipped when the blob and parser version match.

use crate::anchor::{Lang, PARSER_VERSION, ParserCache};
use crate::db::Db;
use crate::db::memory_anchors::{changed_paths, checkout_head};
use crate::db::symbol_anchors::{IndexReport, ParsedFile};
use crate::error::{CoreError, CoreResult};
use ignore::WalkBuilder;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// A UTF-8 relative path with `/` separators, or `None` when a component
/// cannot be represented: two names that differ only in invalid bytes would
/// otherwise share one index key.
fn relative(root: &Path, path: &Path) -> Option<String> {
    let mut parts = Vec::new();
    for component in path.strip_prefix(root).unwrap_or(path).components() {
        parts.push(component.as_os_str().to_str()?.to_string());
    }
    Some(parts.join("/"))
}

/// Reads a walked file only when the canonical path stays inside the checkout:
/// a writer could otherwise swap a symlink between the walk and the read.
fn read_inside(root: &Path, path: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read as _;

    let canonical_root = root.canonicalize()?;
    let canonical = path.canonicalize()?;
    if !canonical.starts_with(&canonical_root) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "path is outside the checkout",
        ));
    }
    let metadata = std::fs::metadata(&canonical)?;
    if !metadata.is_file() || metadata.len() > crate::db::memory_anchors::MAX_ANCHOR_FILE_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "file is too large to index",
        ));
    }
    let limit = crate::db::memory_anchors::MAX_ANCHOR_FILE_BYTES + 1;
    let mut bytes = Vec::new();
    std::fs::File::open(&canonical)?
        .take(limit)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > crate::db::memory_anchors::MAX_ANCHOR_FILE_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "file grew past the index limit",
        ));
    }
    Ok(bytes)
}

fn supported_files(root: &Path) -> (Vec<(String, PathBuf)>, bool) {
    let mut files = Vec::new();
    let mut errors = false;
    for entry in WalkBuilder::new(root)
        .hidden(false)
        .filter_entry(|entry| entry.file_name() != ".git")
        .build()
    {
        let Ok(entry) = entry else {
            errors = true;
            continue;
        };
        if entry.error().is_some() {
            errors = true;
            continue;
        }
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let path = entry.into_path();
        if Lang::from_path(&path).is_none() {
            continue;
        }
        let Some(relative) = relative(root, &path) else {
            continue;
        };
        files.push((relative, path));
    }
    (files, errors)
}

/// A Git checkout is still the one the index saw when Git resolves the path
/// to itself: an empty mount point looks like a directory but has no `.git`.
/// A workspace that was indexed without Git has no commit to prove against,
/// so it may still retire its own files.
fn checkout_available(root: &Path, git_checkout: bool) -> bool {
    root.is_dir()
        && (!git_checkout
            || crate::db::memory_anchors::repo_root(root).is_some_and(|repo| repo == root))
}

/// Whether this checkout still shares the history the stored index saw. A
/// checkout at the same path that is really a replacement repository must not
/// retire files it never had.
fn history_intact(root: &Path, stored: Option<&str>, head: Option<&str>) -> bool {
    let Some(stored) = stored else {
        return true;
    };
    crate::db::memory_anchors::git(root, &["cat-file", "-e", &format!("{stored}^{{commit}}")])
        .is_some()
        || head.is_some_and(|head| {
            crate::db::memory_anchors::git(root, &["merge-base", "--is-ancestor", stored, head])
                .is_some()
        })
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
    // The repository is the canonical top-level path, so every checkout that
    // shares this database gets its own symbols.
    let root = &root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let repo_root = crate::db::memory_anchors::root_key(root);
    let head = checkout_head(root);
    let stored_commit = db.last_symbol_commit(&repo_root).await?;
    // An unborn Git checkout has no HEAD and no stored commit, so its
    // provenance is not persisted: after an unmount the next run cannot tell
    // it from a workspace that never used Git. Persisting that flag needs a
    // per-root settings row; until then only committed checkouts are guarded.
    let git_checkout = head.is_some() || stored_commit.is_some();
    let last = if full { None } else { stored_commit.clone() };
    let changed = if full {
        None
    } else {
        // `changed_paths` takes the stored checkout key: a native non-UTF-8
        // path has no `&str`, while the key round-trips through `native_root`.
        last.as_deref()
            .and_then(|commit| changed_paths(Path::new(&repo_root), commit))
    };
    let meta: HashMap<String, (String, String, String)> =
        sqlx::query_as::<_, (String, String, String, String)>(
            "SELECT file_path, blob_sha, parser_version, parsed_at FROM symbol_parse_meta
             WHERE repo_root = ?1 AND file_path <> ''",
        )
        .bind(&repo_root)
        .fetch_all(db.pool())
        .await?
        .into_iter()
        .map(|(path, blob, version, parsed_at)| (path, (blob, version, parsed_at)))
        .collect();

    if !root.is_dir() {
        return Err(CoreError::Validation(format!(
            "checkout {} is not available; refusing to retire its symbols",
            root.display()
        )));
    }
    let (files, walk_errors) = supported_files(root);
    if walk_errors {
        return Err(CoreError::Validation(
            "the repository walk failed, so the index would be incomplete; fix the unreadable \
             path and run it again"
                .to_string(),
        ));
    }
    // The walk may have raced an unmount or a checkout moved away; retiring
    // from a root that is gone would tombstone every symbol it held.
    if !root.is_dir() {
        return Err(CoreError::Validation(format!(
            "checkout {} disappeared during indexing; keeping its symbols",
            root.display()
        )));
    }
    let mut to_retire = Vec::new();
    // A full index parses every file, so the pre-pass would only waste reads.
    let mut all_blobs = HashMap::new();
    if !full {
        for (relative, path) in &files {
            if std::fs::metadata(path)
                .is_ok_and(|meta| meta.len() > crate::db::memory_anchors::MAX_ANCHOR_FILE_BYTES)
            {
                continue;
            }
            if let Ok(source) = read_inside(root, path) {
                all_blobs.insert(relative.clone(), blake3::hash(&source).to_hex().to_string());
            }
        }
    }
    let mut targets = Vec::new();
    for (relative, path) in &files {
        let current_blob = all_blobs.get(relative).cloned().unwrap_or_default();
        let needs = full
            || changed
                .as_ref()
                .is_none_or(|paths| paths.contains(relative))
            || meta.get(relative).is_none_or(|(blob, version, _)| {
                version != PARSER_VERSION || blob != &current_blob
            });
        if needs {
            targets.push((relative.clone(), path.clone()));
            continue;
        }
        // `meta` was read before `all_blobs`: another index may have parsed
        // this file since. Skip only when the stored row still describes the
        // bytes just hashed; a moved blob or parser must be parsed here.
        let stored: Option<(String, String)> = sqlx::query_as(
            "SELECT blob_sha, parser_version FROM symbol_parse_meta
             WHERE repo_root = ?1 AND file_path = ?2",
        )
        .bind(&repo_root)
        .bind(relative)
        .fetch_optional(db.pool())
        .await?;
        if stored.is_none_or(|(blob, version)| version != PARSER_VERSION || blob != current_blob) {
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
        let indexed: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT file_path FROM symbols
             WHERE repo_root = ?1 AND removed_at IS NULL",
        )
        .bind(&repo_root)
        .fetch_all(db.pool())
        .await?;
        to_retire.extend(
            indexed
                .into_iter()
                .filter(|path| !current.contains(path.as_str())),
        );
    }

    let known: BTreeSet<&str> = meta.keys().map(String::as_str).collect();
    if let Some(paths) = &changed {
        for path in paths {
            let exists = root.join(path).is_file();
            if exists && Lang::from_path(Path::new(path)).is_some() {
                continue;
            }
            // Never indexed as a symbol: nothing to retire.
            if known.contains(path.as_str()) && !walk_errors {
                to_retire.push(path.clone());
            }
        }
    }

    let mut parsed_files = Vec::new();
    let mut read_paths = BTreeSet::new();
    let mut parsers = ParserCache::default();
    for (relative, path) in targets {
        if std::fs::metadata(&path)
            .is_ok_and(|meta| meta.len() > crate::db::memory_anchors::MAX_ANCHOR_FILE_BYTES)
        {
            report.skipped += 1;
            continue;
        }
        let bytes = match read_inside(root, &path) {
            Ok(bytes) => bytes,
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) =>
            {
                // Disappeared after the walk: retire its indexed symbols.
                to_retire.push(relative.clone());
                report.skipped += 1;
                continue;
            }
            Err(err) if err.kind() == std::io::ErrorKind::InvalidData => {
                if root.join(&relative).is_dir() {
                    // Became a directory after the walk: retire its symbols.
                    to_retire.push(relative.clone());
                }
                report.skipped += 1;
                continue;
            }
            Err(err) => {
                return Err(CoreError::Validation(format!(
                    "cannot read {relative}: {err}"
                )));
            }
        };
        if bytes.len() as u64 > crate::db::memory_anchors::MAX_ANCHOR_FILE_BYTES {
            // Anchoring cannot read it either: do not advertise its symbols.
            report.skipped += 1;
            continue;
        }
        read_paths.insert(relative.clone());
        let Some(lang) = Lang::from_path(&path) else {
            continue;
        };
        let blob = blake3::hash(&bytes).to_hex().to_string();
        let Some((source, offsets)) = crate::anchor::decode_source_with_offsets(&relative, &bytes)
        else {
            report.skipped += 1;
            continue;
        };
        if !full
            && meta
                .get(&relative)
                .is_some_and(|(indexed, version, _)| indexed == &blob && version == PARSER_VERSION)
        {
            report.skipped += 1;
            continue;
        }
        let (symbols, broken) =
            parsers.parse_checked_mapped(&relative, &source, lang, offsets.as_deref())?;
        if broken {
            // A partial tree or hash budget can hide a symbol that still
            // exists: retire nothing and keep the index and blob for this file.
            report.skipped += 1;
            continue;
        }
        parsed_files.push(ParsedFile {
            file_path: relative,
            lang,
            symbols,
            blob_sha: blob,
        });
        report.parsed += 1;
    }

    // A path that was read this run is not absent, however it appeared to the
    // earlier changed-path check or the parser (a broken file keeps its index).
    to_retire.retain(|path| !read_paths.contains(path));
    // The parse read one checkout; storing its bytes under this key after the
    // checkout was replaced would describe a different repository.
    if !checkout_available(root, git_checkout) {
        return Err(CoreError::Validation(format!(
            "checkout {} is no longer available; refusing to store its symbols",
            root.display()
        )));
    }
    // A replacement checkout can change a file that still has symbols and
    // delete another. Check its history before publishing the changed file:
    // the retirement refusal below would otherwise leave that file tombstoned
    // under the old commit marker, and a later run could skip it.
    if !full
        && !to_retire.is_empty()
        && let Some(stored) = stored_commit.as_deref()
        && !history_intact(root, Some(stored), head.as_deref())
    {
        return Err(CoreError::Validation(format!(
            "checkout {} does not contain the indexed commit {stored}; refusing to retire its \
             symbols (run `sai anchor index --full` to trust this tree)",
            root.display()
        )));
    }
    // Parsing and retirement are separate writes: a retirement failure can
    // leave the new symbols published with the old marker. One encompassing
    // transaction would roll both back; the insert and removal paths are
    // separate today.
    let (removed, symbols, stored, vanished) = db
        .index_files(&repo_root, root, &parsed_files, head.as_deref())
        .await?;
    to_retire.extend(vanished);
    to_retire.sort();
    to_retire.dedup();
    // A file that vanished between the read and the write was not stored.
    report.skipped += report.parsed.saturating_sub(stored);
    report.parsed = stored;
    report.removed += removed;
    report.symbols = symbols;
    // Parsing may have raced an unmount: `is_dir` alone still succeeds on an
    // empty mount point, and a root Git no longer resolves to itself would
    // turn every path into a false deletion.
    if !to_retire.is_empty() && !checkout_available(root, git_checkout) {
        return Err(CoreError::Validation(format!(
            "checkout {} is no longer available; refusing to retire its symbols",
            root.display()
        )));
    }
    if !full
        && !to_retire.is_empty()
        && let Some(stored) = stored_commit.as_deref()
        && !history_intact(root, Some(stored), head.as_deref())
    {
        return Err(CoreError::Validation(format!(
            "checkout {} does not contain the indexed commit {stored}; refusing to retire its \
             symbols (run `sai anchor index --full` to trust this tree)",
            root.display()
        )));
    }
    for path in to_retire {
        // Each retirement awaits a write, so the checkout can disappear
        // between paths; do not turn a later empty mount point into removals.
        if !checkout_available(root, git_checkout) {
            return Err(CoreError::Validation(format!(
                "checkout {} is no longer available; refusing to retire its symbols",
                root.display()
            )));
        }
        let target = root.join(&path);
        match std::fs::metadata(&target) {
            // Only confirmed absence may retire; an unreadable parent keeps
            // the old index rather than guessing.
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) => {}
            Err(_) => continue,
            Ok(metadata) if metadata.is_file() => {
                // The file still exists: an ignore rule only skips reindexing
                // it, and retiring would tombstone a symbol that live status
                // can still parse. Keep the rows until the file is gone.
                if Lang::from_path(Path::new(&path)).is_some() {
                    continue;
                }
            }
            Ok(_) => {}
        }
        let (expected, parsed_at) = meta
            .get(&path)
            .map_or((None, None), |(blob, _, parsed_at)| {
                (Some(blob.clone()), Some(parsed_at.clone()))
            });
        report.removed += db
            .mark_file_symbols_removed(
                &repo_root,
                &path,
                head.as_deref(),
                expected.as_deref().zip(parsed_at.as_deref()),
            )
            .await?;
    }
    if let Some(commit) = head
        && !walk_errors
    {
        db.set_symbol_index_commit(&repo_root, &commit).await?;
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
            let mut command = Command::new("git");
            command
                .args(["-c", "core.autocrlf=false", "-c", "core.safecrlf=false"])
                .args(args)
                .current_dir(dir.path())
                .env("GIT_AUTHOR_NAME", "test")
                .env("GIT_AUTHOR_EMAIL", "test@example.com")
                .env("GIT_COMMITTER_NAME", "test")
                .env("GIT_COMMITTER_EMAIL", "test@example.com");
            for var in crate::git_history::REPO_ENV_VARS {
                command.env_remove(var);
            }
            for (key, _) in std::env::vars_os() {
                if key.to_string_lossy().starts_with("GIT_CONFIG_") {
                    command.env_remove(key);
                }
            }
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
            for var in crate::git_history::REPO_ENV_VARS {
                command.env_remove(var);
            }
            for (key, _) in std::env::vars_os() {
                if key.to_string_lossy().starts_with("GIT_CONFIG_") {
                    command.env_remove(key);
                }
            }
            assert!(command.status().expect("git").success());
        };
        let excludes = dir.path().join("no-excludes");
        std::fs::write(&excludes, "").expect("excludes");
        config("core.excludesFile", excludes.as_os_str());
        let attributes = dir.path().join("no-attributes");
        std::fs::write(&attributes, "").expect("attributes");
        config("core.attributesFile", attributes.as_os_str());
        // A developer's global excludes must not hide fixture sources.
        std::fs::write(dir.path().join(".gitignore"), "!*/\n!*\n").expect("gitignore");
        std::fs::write(dir.path().join("lib.rs"), "pub fn a() -> i32 { 1 }\n").expect("write");
        run(&["add", "."]);
        run(&[
            "-c",
            "commit.gpgSign=false",
            "-c",
            "core.hooksPath=.git/no-hooks",
            "commit",
            "-qm",
            "first",
        ]);
        dir
    }

    #[tokio::test]
    async fn a_file_that_is_not_utf8_does_not_block_the_rest() {
        let dir = repo();
        std::fs::write(
            dir.path().join("old.py"),
            b"# -*- coding: latin-1 -*-\n# caf\xe9\ndef f():\n    return 1\n",
        )
        .expect("write");
        let db = Db::connect_in_memory().await.expect("db");
        db.migrate().await.expect("migrate");
        let report = index_repo(&db, dir.path(), true).await.expect("index");
        assert_eq!(report.symbols, 2);

        let mut hashes = Vec::new();
        for byte in [0xe9, 0xe8] {
            let source = [
                b"# -*- coding: latin-1 -*-\ndef f():\n    return '".as_slice(),
                &[byte],
                b"'\n",
            ]
            .concat();
            std::fs::write(dir.path().join("old.py"), source).expect("write");
            index_repo(&db, dir.path(), false).await.expect("index");
            let hash: String =
                sqlx::query_scalar("SELECT body_hash FROM symbols WHERE file_path = 'old.py'")
                    .fetch_one(db.pool())
                    .await
                    .expect("hash");
            hashes.push(hash);
        }
        assert_ne!(hashes[0], hashes[1]);
    }

    #[tokio::test]
    async fn tracked_sources_in_hidden_directories_are_indexed() {
        let dir = repo();
        std::fs::create_dir_all(dir.path().join(".github/scripts")).expect("mkdir");
        std::fs::write(
            dir.path().join(".github/scripts/check.py"),
            "def hidden_check():\n    return 1\n",
        )
        .expect("write");
        let git = |args: &[&str]| {
            let mut command = Command::new("git");
            command
                .current_dir(dir.path())
                .args(["-c", "core.autocrlf=false", "-c", "core.safecrlf=false"])
                .args(args)
                .env("GIT_AUTHOR_NAME", "test")
                .env("GIT_AUTHOR_EMAIL", "test@example.com")
                .env("GIT_COMMITTER_NAME", "test")
                .env("GIT_COMMITTER_EMAIL", "test@example.com");
            for var in crate::git_history::REPO_ENV_VARS {
                command.env_remove(var);
            }
            for (key, _) in std::env::vars_os() {
                if key.to_string_lossy().starts_with("GIT_CONFIG_") {
                    command.env_remove(key);
                }
            }
            assert!(command.status().expect("git").success());
        };
        git(&["add", ".github/scripts/check.py"]);
        git(&[
            "-c",
            "commit.gpgSign=false",
            "-c",
            "core.hooksPath=.git/no-hooks",
            "commit",
            "-qm",
            "hidden",
        ]);
        let db = Db::connect_in_memory().await.expect("db");
        db.migrate().await.expect("migrate");
        index_repo(&db, dir.path(), true).await.expect("index");
        let found: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM symbols WHERE file_path = '.github/scripts/check.py'",
        )
        .fetch_one(db.pool())
        .await
        .expect("count");
        assert_eq!(found, 1);
    }

    #[tokio::test]
    async fn a_tombstone_is_counted_once_per_symbol() {
        let dir = repo();
        std::fs::write(
            dir.path().join("lib.rs"),
            "pub fn a() -> i32 { 1 }\npub fn b() -> i32 { 2 }\n",
        )
        .expect("write");
        let db = Db::connect_in_memory().await.expect("db");
        db.migrate().await.expect("migrate");
        index_repo(&db, dir.path(), true).await.expect("full");

        std::fs::write(dir.path().join("lib.rs"), "pub fn a() -> i32 { 1 }\n").expect("write");
        assert_eq!(
            index_repo(&db, dir.path(), true)
                .await
                .expect("full")
                .removed,
            1
        );
        assert_eq!(
            index_repo(&db, dir.path(), true)
                .await
                .expect("full")
                .removed,
            0,
            "an old tombstone is not a new removal"
        );
    }

    #[tokio::test]
    async fn a_declared_python_encoding_changes_the_hashes() {
        let dir = repo();
        let db = Db::connect_in_memory().await.expect("db");
        db.migrate().await.expect("migrate");
        let mut hashes = Vec::new();
        for literal in [b"\xe9".as_slice(), b"\xc3\xa9".as_slice()] {
            let source = [
                b"# -*- coding: latin-1 -*-\ndef f():\n    return '".as_slice(),
                literal,
                b"'\n",
            ]
            .concat();
            std::fs::write(dir.path().join("old.py"), source).expect("write");
            index_repo(&db, dir.path(), true).await.expect("index");
            let hash: String =
                sqlx::query_scalar("SELECT body_hash FROM symbols WHERE file_path = 'old.py'")
                    .fetch_one(db.pool())
                    .await
                    .expect("hash");
            hashes.push(hash);
        }
        assert_ne!(
            hashes[0], hashes[1],
            "the declared encoding decides the text"
        );
    }

    // APFS rejects non-UTF-8 names, so this scenario only exists on Linux-like
    // filesystems.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_non_utf8_name_is_not_folded_into_another_key() {
        use std::os::unix::ffi::OsStrExt;

        let dir = repo();
        let name = std::ffi::OsStr::from_bytes(b"caf\xe9.rs");
        std::fs::write(dir.path().join(name), "pub fn b() -> i32 { 2 }\n").expect("write");
        let db = Db::connect_in_memory().await.expect("db");
        db.migrate().await.expect("migrate");
        index_repo(&db, dir.path(), true).await.expect("index");

        let paths: Vec<String> =
            sqlx::query_scalar("SELECT DISTINCT file_path FROM symbols ORDER BY file_path")
                .fetch_all(db.pool())
                .await
                .expect("paths");
        assert_eq!(paths, ["lib.rs"], "the undecodable name is skipped");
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

    #[tokio::test]
    async fn a_replacement_checkout_does_not_retire_the_previous_symbols() {
        let dir = repo();
        let db = Db::connect_in_memory().await.expect("db");
        db.migrate().await.expect("migrate");
        index_repo(&db, dir.path(), true).await.expect("index");

        // A different repository appears at the same path: its history has
        // never contained the commit the index stored.
        std::fs::remove_dir_all(dir.path().join(".git")).expect("remove git");
        std::fs::remove_file(dir.path().join("lib.rs")).expect("remove source");
        let run = |args: &[&str]| {
            let mut command = Command::new("git");
            command
                .args(["-c", "core.autocrlf=false", "-c", "core.safecrlf=false"])
                .args(args)
                .current_dir(dir.path())
                .env("GIT_AUTHOR_NAME", "test")
                .env("GIT_AUTHOR_EMAIL", "test@example.com")
                .env("GIT_COMMITTER_NAME", "test")
                .env("GIT_COMMITTER_EMAIL", "test@example.com");
            for var in crate::git_history::REPO_ENV_VARS {
                command.env_remove(var);
            }
            assert!(command.status().expect("git").success());
        };
        run(&["init", "-q", "--template="]);
        std::fs::write(dir.path().join("new.rs"), "pub fn new() -> i32 { 1 }\n").expect("write");
        run(&["add", "."]);
        run(&[
            "-c",
            "commit.gpgSign=false",
            "-c",
            "core.hooksPath=.git/no-hooks",
            "commit",
            "-qm",
            "replacement",
        ]);

        let err = index_repo(&db, dir.path(), false)
            .await
            .expect_err("refuse to retire");
        assert!(err.to_string().contains("refusing to retire"), "{err}");
        let live: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM symbols WHERE file_path = 'lib.rs' AND removed_at IS NULL",
        )
        .fetch_one(db.pool())
        .await
        .expect("count");
        assert_eq!(live, 1, "the previous checkout keeps its symbols");

        // A full re-index is the explicit recovery after legitimate history
        // rewriting: it trusts this tree and retires the old symbols.
        index_repo(&db, dir.path(), true)
            .await
            .expect("a full re-index recovers");
        let live: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM symbols WHERE file_path = 'lib.rs' AND removed_at IS NULL",
        )
        .fetch_one(db.pool())
        .await
        .expect("count");
        assert_eq!(live, 0, "the full re-index retires the old symbols");
    }

    #[tokio::test]
    async fn a_replacement_checkout_keeps_the_changed_files_symbols() {
        let dir = repo();
        let git = |args: &[&str]| {
            let mut command = Command::new("git");
            command
                .args(["-c", "core.autocrlf=false", "-c", "core.safecrlf=false"])
                .args(args)
                .current_dir(dir.path())
                .env("GIT_AUTHOR_NAME", "test")
                .env("GIT_AUTHOR_EMAIL", "test@example.com")
                .env("GIT_COMMITTER_NAME", "test")
                .env("GIT_COMMITTER_EMAIL", "test@example.com");
            for var in crate::git_history::REPO_ENV_VARS {
                command.env_remove(var);
            }
            for (key, _) in std::env::vars_os() {
                if key.to_string_lossy().starts_with("GIT_CONFIG_") {
                    command.env_remove(key);
                }
            }
            assert!(command.status().expect("git").success());
        };
        std::fs::write(dir.path().join("old.rs"), "pub fn old() -> i32 { 1 }\n").expect("write");
        git(&["add", "old.rs"]);
        git(&[
            "-c",
            "commit.gpgSign=false",
            "-c",
            "core.hooksPath=.git/no-hooks",
            "commit",
            "-qm",
            "old",
        ]);
        let db = Db::connect_in_memory().await.expect("db");
        db.migrate().await.expect("migrate");
        index_repo(&db, dir.path(), true).await.expect("index");
        let original: String = sqlx::query_scalar(
            "SELECT signature_hash FROM symbols
             WHERE file_path = 'lib.rs' AND qualified_name = 'a'",
        )
        .fetch_one(db.pool())
        .await
        .expect("hash");

        // The replacement changes one indexed file and deletes another, so
        // the deletion guard must refuse before the changed file is stored.
        std::fs::remove_dir_all(dir.path().join(".git")).expect("remove git");
        std::fs::remove_file(dir.path().join("old.rs")).expect("remove old");
        std::fs::write(dir.path().join("lib.rs"), "pub fn changed() -> i32 { 2 }\n")
            .expect("write");
        git(&["init", "-q", "--template="]);
        git(&["add", "."]);
        git(&[
            "-c",
            "commit.gpgSign=false",
            "-c",
            "core.hooksPath=.git/no-hooks",
            "commit",
            "-qm",
            "replacement",
        ]);

        let err = index_repo(&db, dir.path(), false)
            .await
            .expect_err("refuse to retire");
        assert!(err.to_string().contains("refusing to retire"), "{err}");
        let live: Vec<(String, String)> = sqlx::query_as(
            "SELECT qualified_name, signature_hash FROM symbols
             WHERE file_path = 'lib.rs' AND removed_at IS NULL",
        )
        .fetch_all(db.pool())
        .await
        .expect("rows");
        assert_eq!(
            live,
            [("a".to_string(), original)],
            "the refusal preserves every previous symbol"
        );
    }

    #[tokio::test]
    async fn a_non_git_workspace_can_retire_a_deleted_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.rs"), "fn a() {}\n").expect("write");
        let db = Db::connect_in_memory().await.expect("db");
        db.migrate().await.expect("migrate");
        let first = index_repo(&db, dir.path(), true).await.expect("index");
        assert_eq!(first.symbols, 1);

        std::fs::remove_file(dir.path().join("a.rs")).expect("remove");
        let second = index_repo(&db, dir.path(), false).await.expect("retire");
        assert_eq!(second.removed, 1);
    }

    #[tokio::test]
    async fn an_unmounted_checkout_does_not_retire_its_symbols() {
        let dir = repo();
        let db = Db::connect_in_memory().await.expect("db");
        db.migrate().await.expect("migrate");
        index_repo(&db, dir.path(), true).await.expect("index");
        let before: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM symbols WHERE removed_at IS NULL")
                .fetch_one(db.pool())
                .await
                .expect("count");

        // An empty mount point still passes `is_dir`; only Git proves it is
        // the same checkout.
        std::fs::remove_dir_all(dir.path().join(".git")).expect("unmount");
        std::fs::remove_file(dir.path().join("lib.rs")).expect("remove");
        let err = index_repo(&db, dir.path(), false)
            .await
            .expect_err("refuse to retire");
        assert!(err.to_string().contains("no longer available"), "{err}");
        let after: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM symbols WHERE removed_at IS NULL")
                .fetch_one(db.pool())
                .await
                .expect("count");
        assert_eq!(after, before);
    }
}
