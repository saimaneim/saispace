//! Persistence for symbol parsing metadata, symbols and symbol anchors.

use crate::anchor::{
    AnchorKind, AnchorSnapshot, Lang, ParsedSymbol, Policy, SymbolSnapshot, evaluate_staleness,
};
use crate::db::Db;
use crate::error::{CoreError, CoreResult};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use uuid::Uuid;

type LegacyAnchorRow = (Uuid, String, String, String, Option<String>, String, String);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolRow {
    pub id: i64,
    pub file_path: String,
    pub lang: String,
    pub kind: String,
    pub qualified_name: String,
    pub start_line: i64,
    pub end_line: i64,
    pub body_hash: String,
    pub signature_hash: String,
    pub content_hash: String,
    pub removed_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnchorStatus {
    pub memory_id: Uuid,
    pub symbol_id: Option<i64>,
    pub repo_root: String,
    pub file_path: String,
    pub qualified_name: String,
    pub kind: String,
    pub anchor_kind: String,
    pub anchor_hash: String,
    pub observed_hash: String,
    pub verdict: String,
    pub reason: Option<String>,
    pub commit: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefreshReport {
    pub checked: usize,
    pub rows: Vec<AnchorStatus>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexReport {
    pub files: usize,
    pub parsed: usize,
    pub skipped: usize,
    pub removed: usize,
    pub symbols: usize,
}

pub struct ParsedFile {
    pub file_path: String,
    pub lang: Lang,
    pub symbols: Vec<ParsedSymbol>,
    pub blob_sha: String,
}

#[derive(Debug, sqlx::FromRow)]
struct AnchorDbRow {
    anchor_id: i64,
    symbol_id: i64,
    memory_id: Uuid,
    repo_root: String,
    file_path: String,
    qualified_name: String,
    kind: String,
    anchor_kind: String,
    anchor_hash: String,
    body_hash: String,
    signature_hash: String,
    removed_at: Option<String>,
    last_commit: Option<String>,
}

impl AnchorDbRow {
    fn status(self) -> AnchorStatus {
        let policy_kind = AnchorKind::parse(&self.anchor_kind).unwrap_or(AnchorKind::Body);
        let observed_hash = if policy_kind == AnchorKind::Signature {
            self.signature_hash.clone()
        } else {
            self.body_hash.clone()
        };
        let verdict = evaluate_staleness(
            &AnchorSnapshot {
                kind: policy_kind,
                hash: self.anchor_hash.clone(),
            },
            Some(&SymbolSnapshot {
                body_hash: self.body_hash,
                signature_hash: self.signature_hash,
                content_hash: String::new(),
                file_exists: self.removed_at.is_none(),
                removed: self.removed_at.is_some(),
            }),
            &Policy {
                anchor_kind: policy_kind,
            },
        );
        let unknown_root = self.repo_root.is_empty() && verdict.as_str() == "fresh";
        AnchorStatus {
            memory_id: self.memory_id,
            symbol_id: Some(self.symbol_id),
            repo_root: self.repo_root,
            file_path: self.file_path,
            qualified_name: self.qualified_name,
            kind: self.kind,
            anchor_kind: self.anchor_kind,
            anchor_hash: self.anchor_hash,
            observed_hash,
            verdict: if unknown_root {
                "stale".to_string()
            } else {
                verdict.as_str().to_string()
            },
            reason: if unknown_root {
                Some("unknown_repository".to_string())
            } else {
                verdict.reason().map(|r| r.as_str().to_string())
            },
            commit: self.last_commit,
        }
    }
}

/// How far the index behind a verdict can be trusted against the disk.
enum IndexTrust {
    /// The file on disk is the content the symbols were parsed from.
    Matches,
    /// The file no longer exists.
    Missing,
    /// Unindexed repository, deleted parse record or an edited file.
    Outdated,
}

impl IndexTrust {
    fn check(repo_root: &str, file_path: &str, indexed: Option<&str>) -> Self {
        if repo_root.is_empty() {
            return Self::Outdated;
        }
        let bytes = match std::fs::read(std::path::Path::new(repo_root).join(file_path)) {
            Ok(bytes) => bytes,
            // Only a missing file is evidence of a removal: a file we may not
            // read is unverifiable, not orphaned.
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Self::Missing,
            Err(_) => return Self::Outdated,
        };
        let disk = blake3::hash(&bytes).to_hex().to_string();
        if indexed == Some(disk.as_str()) {
            Self::Matches
        } else {
            Self::Outdated
        }
    }
}

/// Byte ranges where `text` names the full `name`, not part of a longer one.
fn qualified_mentions(text: &str, name: &str) -> Vec<std::ops::Range<usize>> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    if !name.contains("::") {
        return Vec::new();
    }
    text.match_indices(name)
        .map(|(start, found)| start..start + found.len())
        .filter(|range| {
            !text[..range.start].ends_with(|c: char| word(c) || c == ':')
                && !text[range.end..].starts_with(|c: char| word(c) || c == ':')
        })
        .collect()
}

/// A bare `name`, never part of a longer identifier or of `Other::name`.
fn mentions_identifier(text: &str, name: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(name).any(|(start, found)| {
        !text[..start].ends_with(|c: char| word(c) || c == ':')
            && !text[start + found.len()..].starts_with(|c: char| word(c) || c == ':')
    })
}

/// Whether `file` still has the content the legacy anchor recorded.
///
/// The recorded blob is the committed one, so `git hash-object` also catches
/// uncommitted edits; anchors without a blob fall back to the commit diff.
/// An unknown or missing repository can never be proven unchanged.
fn file_unchanged(repo_root: &str, file: &str, commit: &str, blob: Option<&str>) -> bool {
    if repo_root.is_empty() {
        return false;
    }
    let root = std::path::Path::new(repo_root);
    if let Some(blob) = blob {
        return crate::db::memory_anchors::git(root, &["hash-object", "--", file])
            .is_some_and(|current| current.trim() == blob);
    }
    crate::db::memory_anchors::changed_paths(root, commit)
        .is_some_and(|paths| !paths.contains(file))
}

impl Db {
    /// Persists every parsed file in one transaction. A 5k-file full index
    /// otherwise pays 5k WAL commits.
    ///
    /// # Errors
    ///
    /// Returns an error if the transaction fails.
    pub async fn index_files(
        &self,
        repo_root: &str,
        files: &[ParsedFile],
        commit: Option<&str>,
    ) -> CoreResult<(usize, usize)> {
        if files.is_empty() {
            return Ok((0, 0));
        }
        let now = Utc::now().to_rfc3339();
        let mut tx = self.pool().begin().await?;
        let mut removed = 0usize;
        let mut parsed_symbols = 0usize;
        let mut existing: HashMap<String, Vec<(i64, String, String)>> = HashMap::new();
        for (id, file_path, qualified_name, kind) in
            sqlx::query_as::<_, (i64, String, String, String)>(
                "SELECT id, file_path, qualified_name, kind FROM symbols WHERE repo_root = ?1",
            )
            .bind(repo_root)
            .fetch_all(&mut *tx)
            .await?
        {
            existing
                .entry(file_path)
                .or_default()
                .push((id, qualified_name, kind));
        }
        for file in files {
            let fresh: BTreeSet<(&str, &str)> = file
                .symbols
                .iter()
                .map(|symbol| (symbol.qualified_name.as_str(), symbol.kind.as_str()))
                .collect();
            for symbol in &file.symbols {
                sqlx::query(
                    "INSERT INTO symbols
                     (repo_root, file_path, lang, kind, qualified_name, start_byte, end_byte,
                      start_line, end_line, content_hash, signature_hash, body_hash,
                      last_seen_commit, removed_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, NULL)
                     ON CONFLICT(repo_root, file_path, qualified_name, kind) DO UPDATE SET
                       lang = excluded.lang,
                       start_byte = excluded.start_byte,
                       end_byte = excluded.end_byte,
                       start_line = excluded.start_line,
                       end_line = excluded.end_line,
                       content_hash = excluded.content_hash,
                       signature_hash = excluded.signature_hash,
                       body_hash = excluded.body_hash,
                       last_seen_commit = excluded.last_seen_commit,
                       removed_at = NULL",
                )
                .bind(repo_root)
                .bind(&file.file_path)
                .bind(file.lang.as_str())
                .bind(&symbol.kind)
                .bind(&symbol.qualified_name)
                .bind(symbol.start_byte)
                .bind(symbol.end_byte)
                .bind(symbol.start_line)
                .bind(symbol.end_line)
                .bind(&symbol.content_hash)
                .bind(&symbol.signature_hash)
                .bind(&symbol.body_hash)
                .bind(commit)
                .execute(&mut *tx)
                .await?;
            }
            for (id, qualified_name, kind) in existing.remove(&file.file_path).unwrap_or_default() {
                if fresh.contains(&(qualified_name.as_str(), kind.as_str())) {
                    continue;
                }
                let updated = sqlx::query(
                    "UPDATE symbols SET removed_at = COALESCE(removed_at, ?1), last_seen_commit = ?2
                     WHERE id = ?3 AND removed_at IS NULL",
                )
                .bind(&now)
                .bind(commit)
                .bind(id)
                .execute(&mut *tx)
                .await?;
                removed += usize::try_from(updated.rows_affected()).unwrap_or(0);
            }
            sqlx::query(
                "INSERT INTO symbol_parse_meta
                   (repo_root, file_path, blob_sha, parser_version, parsed_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(repo_root, file_path) DO UPDATE SET
                   blob_sha = excluded.blob_sha,
                   parser_version = excluded.parser_version,
                   parsed_at = excluded.parsed_at",
            )
            .bind(repo_root)
            .bind(&file.file_path)
            .bind(&file.blob_sha)
            .bind(crate::anchor::PARSER_VERSION)
            .bind(&now)
            .execute(&mut *tx)
            .await?;
            parsed_symbols += file.symbols.len();
        }
        tx.commit().await?;
        Ok((removed, parsed_symbols))
    }

    /// Replaces one file's symbols, marking missing ones as removed instead of
    /// deleting them, and drops its parse metadata.
    ///
    /// # Errors
    ///
    /// Returns an error if the transaction fails.
    pub async fn index_symbols(
        &self,
        repo_root: &str,
        file_path: &str,
        lang: Lang,
        commit: Option<&str>,
        symbols: &[ParsedSymbol],
    ) -> CoreResult<usize> {
        let now = Utc::now().to_rfc3339();
        let mut tx = self.pool().begin().await?;
        let existing: Vec<(i64, String, String)> = sqlx::query_as(
            "SELECT id, qualified_name, kind FROM symbols
                 WHERE repo_root = ?1 AND file_path = ?2",
        )
        .bind(repo_root)
        .bind(file_path)
        .fetch_all(&mut *tx)
        .await?;
        let fresh: BTreeSet<(&str, &str)> = symbols
            .iter()
            .map(|symbol| (symbol.qualified_name.as_str(), symbol.kind.as_str()))
            .collect();

        for symbol in symbols {
            sqlx::query(
                "INSERT INTO symbols
                 (repo_root, file_path, lang, kind, qualified_name, start_byte, end_byte,
                  start_line, end_line, content_hash, signature_hash, body_hash,
                  last_seen_commit, removed_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, NULL)
                 ON CONFLICT(repo_root, file_path, qualified_name, kind) DO UPDATE SET
                   lang = excluded.lang,
                   start_byte = excluded.start_byte,
                   end_byte = excluded.end_byte,
                   start_line = excluded.start_line,
                   end_line = excluded.end_line,
                   content_hash = excluded.content_hash,
                   signature_hash = excluded.signature_hash,
                   body_hash = excluded.body_hash,
                   last_seen_commit = excluded.last_seen_commit,
                   removed_at = NULL",
            )
            .bind(repo_root)
            .bind(file_path)
            .bind(lang.as_str())
            .bind(&symbol.kind)
            .bind(&symbol.qualified_name)
            .bind(symbol.start_byte)
            .bind(symbol.end_byte)
            .bind(symbol.start_line)
            .bind(symbol.end_line)
            .bind(&symbol.content_hash)
            .bind(&symbol.signature_hash)
            .bind(&symbol.body_hash)
            .bind(commit)
            .execute(&mut *tx)
            .await?;
        }

        let mut removed = 0;
        for (id, qualified_name, kind) in existing {
            if fresh.contains(&(qualified_name.as_str(), kind.as_str())) {
                continue;
            }
            let updated = sqlx::query(
                "UPDATE symbols SET removed_at = COALESCE(removed_at, ?1), last_seen_commit = ?2
                 WHERE id = ?3 AND removed_at IS NULL",
            )
            .bind(&now)
            .bind(commit)
            .bind(id)
            .execute(&mut *tx)
            .await?;
            removed += usize::try_from(updated.rows_affected()).unwrap_or(0);
        }
        // This path has no blob hash, so the next index must reparse the file.
        sqlx::query("DELETE FROM symbol_parse_meta WHERE repo_root = ?1 AND file_path = ?2")
            .bind(repo_root)
            .bind(file_path)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(removed)
    }

    /// Marks every live symbol of a file as removed.
    ///
    /// # Errors
    ///
    /// Returns an error if the update fails.
    pub async fn mark_file_symbols_removed(
        &self,
        repo_root: &str,
        file_path: &str,
        commit: Option<&str>,
    ) -> CoreResult<usize> {
        let now = Utc::now().to_rfc3339();
        let mut tx = self.pool().begin().await?;
        let updated = sqlx::query(
            "UPDATE symbols SET removed_at = COALESCE(removed_at, ?1), last_seen_commit = ?2
             WHERE repo_root = ?3 AND file_path = ?4 AND removed_at IS NULL",
        )
        .bind(now)
        .bind(commit)
        .bind(repo_root)
        .bind(file_path)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM symbol_parse_meta WHERE repo_root = ?1 AND file_path = ?2")
            .bind(repo_root)
            .bind(file_path)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(usize::try_from(updated.rows_affected()).unwrap_or(0))
    }

    /// Adds or updates one legacy file anchor without deleting the others.
    ///
    /// # Errors
    ///
    /// Returns an error outside a Git repository or without a HEAD commit.
    pub async fn add_file_anchor(
        &self,
        memory_id: Uuid,
        root: &std::path::Path,
        file: &str,
    ) -> CoreResult<()> {
        let repo = crate::db::memory_anchors::repo_root(root)
            .ok_or_else(|| CoreError::Validation("not a git repository".to_string()))?;
        let commit = crate::db::memory_anchors::head_commit(&repo).ok_or_else(|| {
            CoreError::Validation("the repository has no HEAD commit".to_string())
        })?;
        let candidate = repo.join(file);
        let relative = crate::db::memory_anchors::relative_posix(&repo, &candidate)
            .ok_or_else(|| CoreError::Validation(format!("{file} is outside the repository")))?;
        let blob = crate::db::memory_anchors::git(&repo, &["hash-object", "--", &relative])
            .map(|out| out.trim().to_string());
        sqlx::query(
            "INSERT INTO memory_anchors
             (memory_id, repo_root, file_path, anchor_commit, blob_sha, staleness_state, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'fresh', ?6)
             ON CONFLICT(memory_id, repo_root, file_path) DO UPDATE SET
               anchor_commit = excluded.anchor_commit,
               blob_sha = excluded.blob_sha,
               staleness_state = 'fresh'",
        )
        .bind(memory_id)
        .bind(repo.to_string_lossy().to_string())
        .bind(relative)
        .bind(commit)
        .bind(blob)
        .bind(Utc::now().to_rfc3339())
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// # Errors
    ///
    /// Returns an error if the metadata cannot be written.
    pub async fn record_symbol_parse(
        &self,
        repo_root: &str,
        file_path: &str,
        blob_sha: &str,
        parser_version: &str,
        parsed_at: &str,
    ) -> CoreResult<()> {
        sqlx::query(
            "INSERT INTO symbol_parse_meta
               (repo_root, file_path, blob_sha, parser_version, parsed_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(repo_root, file_path) DO UPDATE SET
               blob_sha = excluded.blob_sha,
               parser_version = excluded.parser_version,
               parsed_at = excluded.parsed_at",
        )
        .bind(repo_root)
        .bind(file_path)
        .bind(blob_sha)
        .bind(parser_version)
        .bind(parsed_at)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// # Errors
    ///
    /// Returns an error if the metadata cannot be read.
    pub async fn symbol_parse_meta(
        &self,
        repo_root: &str,
        file_path: &str,
    ) -> CoreResult<Option<(String, String, String)>> {
        Ok(sqlx::query_as(
            "SELECT blob_sha, parser_version, parsed_at FROM symbol_parse_meta
             WHERE repo_root = ?1 AND file_path = ?2",
        )
        .bind(repo_root)
        .bind(file_path)
        .fetch_optional(self.pool())
        .await?)
    }

    /// # Errors
    ///
    /// Returns an error if the last commit cannot be read.
    pub async fn last_symbol_commit(&self, repo_root: &str) -> CoreResult<Option<String>> {
        Ok(sqlx::query_scalar(
            "SELECT blob_sha FROM symbol_parse_meta WHERE repo_root = ?1 AND file_path = ''",
        )
        .bind(repo_root)
        .fetch_optional(self.pool())
        .await?)
    }

    /// Stores the commit the incremental index starts from.
    ///
    /// # Errors
    ///
    /// Returns an error if the marker cannot be written.
    pub async fn set_symbol_index_commit(&self, repo_root: &str, commit: &str) -> CoreResult<()> {
        self.record_symbol_parse(
            repo_root,
            "",
            commit,
            crate::anchor::PARSER_VERSION,
            &Utc::now().to_rfc3339(),
        )
        .await
    }

    /// # Errors
    ///
    /// Returns an error if the symbol cannot be resolved.
    pub async fn symbol_id(
        &self,
        repo_root: &str,
        file_path: &str,
        qualified_name: &str,
    ) -> CoreResult<Option<i64>> {
        let ids: Vec<i64> = sqlx::query_scalar(
            "SELECT id FROM symbols WHERE repo_root = ?1 AND file_path = ?2
             AND qualified_name = ?3 AND removed_at IS NULL ORDER BY id LIMIT 2",
        )
        .bind(repo_root)
        .bind(file_path)
        .bind(qualified_name)
        .fetch_all(self.pool())
        .await?;
        match ids.as_slice() {
            [] => Ok(None),
            [id] => Ok(Some(*id)),
            _ => Err(CoreError::Validation(format!(
                "symbol '{qualified_name}' is ambiguous in {file_path}; add its kind or rename it"
            ))),
        }
    }

    /// Resolves a symbol even after it moved, so an old anchor can be
    /// replaced. Ambiguity is still an error.
    ///
    /// # Errors
    ///
    /// Returns an error if more than one symbol matches.
    pub async fn symbol_id_any(
        &self,
        repo_root: &str,
        file_path: &str,
        qualified_name: &str,
    ) -> CoreResult<Option<i64>> {
        let ids: Vec<i64> = sqlx::query_scalar(
            "SELECT id FROM symbols WHERE repo_root = ?1 AND file_path = ?2
             AND qualified_name = ?3 ORDER BY id LIMIT 2",
        )
        .bind(repo_root)
        .bind(file_path)
        .bind(qualified_name)
        .fetch_all(self.pool())
        .await?;
        match ids.as_slice() {
            [] => Ok(None),
            [id] => Ok(Some(*id)),
            _ => Err(CoreError::Validation(format!(
                "symbol '{qualified_name}' is ambiguous in {file_path}; add its kind or rename it"
            ))),
        }
    }

    /// Moves a memory's anchor from an old symbol to a new one in a single
    /// transaction, for a symbol that moved to another file.
    ///
    /// # Errors
    ///
    /// Returns an error if the old anchor is missing or the new symbol is
    /// removed.
    pub async fn replace_symbol_anchor(
        &self,
        memory_id: Uuid,
        old_symbol_id: i64,
        new_symbol_id: i64,
        kind: AnchorKind,
    ) -> CoreResult<()> {
        let (body_hash, signature_hash, removed): (String, String, Option<String>) =
            sqlx::query_as(
                "SELECT body_hash, signature_hash, removed_at FROM symbols WHERE id = ?1",
            )
            .bind(new_symbol_id)
            .fetch_one(self.pool())
            .await?;
        if removed.is_some() {
            return Err(CoreError::Validation(
                "cannot anchor a removed symbol; re-index first".to_string(),
            ));
        }
        let hash = match kind {
            AnchorKind::Body => body_hash,
            AnchorKind::Signature => signature_hash,
            AnchorKind::File => {
                return Err(CoreError::Validation(
                    "file anchors use the legacy memory_anchors table".to_string(),
                ));
            }
        };
        let mut tx = self.pool().begin().await?;
        let deleted =
            sqlx::query("DELETE FROM symbol_anchors WHERE memory_id = ?1 AND symbol_id = ?2")
                .bind(memory_id)
                .bind(old_symbol_id)
                .execute(&mut *tx)
                .await?;
        if deleted.rows_affected() == 0 {
            return Err(CoreError::Validation(format!(
                "memory {memory_id} has no anchor on the old symbol"
            )));
        }
        sqlx::query(
            "INSERT INTO symbol_anchors
             (memory_id, symbol_id, anchor_kind, anchor_hash, staleness_state, created_at)
             VALUES (?1, ?2, ?3, ?4, 'fresh', ?5)
             ON CONFLICT(memory_id, symbol_id) DO UPDATE SET
               anchor_kind = excluded.anchor_kind,
               anchor_hash = excluded.anchor_hash,
               staleness_state = 'fresh',
               stale_reason = NULL,
               checked_at = NULL,
               observed_hash = NULL",
        )
        .bind(memory_id)
        .bind(new_symbol_id)
        .bind(kind.as_str())
        .bind(hash)
        .bind(Utc::now().to_rfc3339())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// # Errors
    ///
    /// Returns an error if the symbol or memory does not exist.
    pub async fn add_symbol_anchor(
        &self,
        memory_id: Uuid,
        symbol_id: i64,
        kind: AnchorKind,
    ) -> CoreResult<()> {
        let (body_hash, signature_hash, removed): (String, String, Option<String>) =
            sqlx::query_as(
                "SELECT body_hash, signature_hash, removed_at FROM symbols WHERE id = ?1",
            )
            .bind(symbol_id)
            .fetch_one(self.pool())
            .await?;
        if removed.is_some() {
            return Err(CoreError::Validation(
                "cannot anchor a removed symbol; re-index first".to_string(),
            ));
        }
        let hash = match kind {
            AnchorKind::Body => body_hash,
            AnchorKind::Signature => signature_hash,
            AnchorKind::File => {
                return Err(CoreError::Validation(
                    "file anchors use the legacy memory_anchors table".to_string(),
                ));
            }
        };
        sqlx::query(
            "INSERT INTO symbol_anchors
             (memory_id, symbol_id, anchor_kind, anchor_hash, staleness_state, created_at)
             VALUES (?1, ?2, ?3, ?4, 'fresh', ?5)
             ON CONFLICT(memory_id, symbol_id) DO UPDATE SET
               anchor_kind = excluded.anchor_kind,
               anchor_hash = excluded.anchor_hash,
               staleness_state = 'fresh',
               stale_reason = NULL,
               checked_at = NULL,
               observed_hash = NULL",
        )
        .bind(memory_id)
        .bind(symbol_id)
        .bind(kind.as_str())
        .bind(hash)
        .bind(Utc::now().to_rfc3339())
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Reads one anchor with the symbol fields a verdict needs.
    async fn anchor_row(&self, anchor_id: i64) -> CoreResult<Option<AnchorDbRow>> {
        Ok(sqlx::query_as(
            "SELECT a.id AS anchor_id, s.id AS symbol_id, a.memory_id, s.repo_root,
                    s.file_path, s.qualified_name, s.kind, a.anchor_kind, a.anchor_hash,
                    s.body_hash, s.signature_hash, s.removed_at,
                    s.last_seen_commit AS last_commit
             FROM symbol_anchors a JOIN symbols s ON s.id = a.symbol_id
             WHERE a.id = ?1",
        )
        .bind(anchor_id)
        .fetch_optional(self.pool())
        .await?)
    }

    /// A verdict is only fresh when the index that produced the hashes still
    /// describes the file on disk. Search applies the same rule.
    async fn checked_status(&self, row: AnchorDbRow) -> CoreResult<AnchorStatus> {
        let removed = row.removed_at.is_some();
        let repo_root = row.repo_root.clone();
        let file_path = row.file_path.clone();
        let mut status = row.status();
        if status.verdict == "fresh" && !removed {
            let indexed = self
                .symbol_parse_meta(&repo_root, &file_path)
                .await?
                .map(|(blob, _, _)| blob);
            let trust = IndexTrust::check(&repo_root, &file_path, indexed.as_deref());
            match trust {
                IndexTrust::Matches => {}
                IndexTrust::Missing => {
                    status.verdict = "orphaned".to_string();
                    status.reason = Some("file_removed".to_string());
                }
                IndexTrust::Outdated => {
                    status.verdict = "stale".to_string();
                    status.reason = Some("file_changed".to_string());
                }
            }
        }
        Ok(status)
    }

    /// Writes a verdict only when the anchor still holds the hash it was
    /// computed from; a concurrent re-anchor must not be overwritten.
    async fn write_verdict(
        &self,
        anchor_id: i64,
        expected_hash: &str,
        status: &AnchorStatus,
        now: &str,
    ) -> CoreResult<bool> {
        let written = sqlx::query(
            "UPDATE symbol_anchors SET staleness_state = ?1, stale_reason = ?2,
             checked_at = ?3, observed_hash = ?4 WHERE id = ?5 AND anchor_hash = ?6",
        )
        .bind(&status.verdict)
        .bind(&status.reason)
        .bind(now)
        .bind(&status.observed_hash)
        .bind(anchor_id)
        .bind(expected_hash)
        .execute(self.pool())
        .await?;
        Ok(written.rows_affected() > 0)
    }

    /// # Errors
    ///
    /// Returns an error if the anchors cannot be read.
    pub async fn symbol_anchor_status(&self, memory_id: Uuid) -> CoreResult<Vec<AnchorStatus>> {
        let rows: Vec<AnchorDbRow> = sqlx::query_as(
            "SELECT a.id AS anchor_id, s.id AS symbol_id, a.memory_id, s.repo_root,
                    s.file_path, s.qualified_name, s.kind, a.anchor_kind, a.anchor_hash,
                    s.body_hash, s.signature_hash, s.removed_at,
                    s.last_seen_commit AS last_commit
             FROM symbol_anchors a JOIN symbols s ON s.id = a.symbol_id
             WHERE a.memory_id = ?1 ORDER BY s.file_path, s.qualified_name",
        )
        .bind(memory_id)
        .fetch_all(self.pool())
        .await?;
        let mut statuses = Vec::with_capacity(rows.len());
        for row in rows {
            statuses.push(self.checked_status(row).await?);
        }
        Ok(statuses)
    }

    /// # Errors
    ///
    /// Returns an error if the anchors cannot be read.
    pub async fn all_symbol_anchor_status(&self) -> CoreResult<Vec<AnchorStatus>> {
        let rows: Vec<AnchorDbRow> = sqlx::query_as(
            "SELECT a.id AS anchor_id, s.id AS symbol_id, a.memory_id, s.repo_root,
                    s.file_path, s.qualified_name, s.kind, a.anchor_kind, a.anchor_hash,
                    s.body_hash, s.signature_hash, s.removed_at,
                    s.last_seen_commit AS last_commit
             FROM symbol_anchors a JOIN symbols s ON s.id = a.symbol_id
             ORDER BY a.memory_id, s.file_path, s.qualified_name",
        )
        .fetch_all(self.pool())
        .await?;
        let mut statuses = Vec::with_capacity(rows.len());
        for row in rows {
            statuses.push(self.checked_status(row).await?);
        }
        Ok(statuses)
    }

    /// Backfills legacy file anchors by matching a unique symbol name in the
    /// memory text. Rows that cannot be resolved stay as file anchors.
    ///
    /// # Errors
    ///
    /// Returns an error if the data cannot be read or written.
    pub async fn backfill_file_anchors(&self) -> CoreResult<usize> {
        let rows: Vec<LegacyAnchorRow> = sqlx::query_as(
            "SELECT a.memory_id, a.repo_root, a.file_path, a.anchor_commit, a.blob_sha,
                        m.title, m.content
                 FROM memory_anchors a JOIN memories m ON m.id = a.memory_id",
        )
        .fetch_all(self.pool())
        .await?;
        let mut moved = 0;
        for (memory_id, repo_root, file_path, anchor_commit, blob_sha, title, content) in rows {
            // A symbol parsed now only describes what the memory saw when the
            // file has not moved since the legacy anchor's commit.
            if !file_unchanged(&repo_root, &file_path, &anchor_commit, blob_sha.as_deref()) {
                continue;
            }
            // The legacy anchor proves what the memory saw; the index must
            // also describe that same content, or its hashes are outdated.
            let disk = std::fs::read(std::path::Path::new(&repo_root).join(&file_path))
                .ok()
                .map(|bytes| blake3::hash(&bytes).to_hex().to_string());
            let indexed = self
                .symbol_parse_meta(&repo_root, &file_path)
                .await?
                .map(|(blob, _, _)| blob);
            if indexed.is_none() || indexed != disk {
                continue;
            }
            let text = format!("{title}\n{content}");
            let symbols: Vec<(i64, String, String)> = sqlx::query_as(
                "SELECT id, qualified_name, body_hash FROM symbols
                 WHERE repo_root = ?1 AND file_path = ?2 AND removed_at IS NULL",
            )
            .bind(&repo_root)
            .bind(&file_path)
            .fetch_all(self.pool())
            .await?;
            let mut rest = text.clone();
            for (_, qualified, _) in &symbols {
                for range in qualified_mentions(&text, qualified) {
                    let blank = " ".repeat(range.len());
                    rest.replace_range(range, &blank);
                }
            }
            let matches: Vec<_> = symbols
                .into_iter()
                .filter(|(_, qualified, _)| {
                    !qualified_mentions(&text, qualified).is_empty()
                        || qualified
                            .rsplit("::")
                            .next()
                            .is_some_and(|name| mentions_identifier(&rest, name))
                })
                .collect();
            let [(symbol_id, _, body_hash)] = matches.as_slice() else {
                continue;
            };
            let inserted = sqlx::query(
                "INSERT OR IGNORE INTO symbol_anchors
                 (memory_id, symbol_id, anchor_kind, anchor_hash, created_at)
                 VALUES (?1, ?2, 'body', ?3, ?4)",
            )
            .bind(memory_id)
            .bind(symbol_id)
            .bind(body_hash)
            .bind(Utc::now().to_rfc3339())
            .execute(self.pool())
            .await?;
            moved += usize::try_from(inserted.rows_affected()).unwrap_or(0);
        }
        Ok(moved)
    }

    /// Re-evaluates every symbol anchor and stores its verdict.
    ///
    /// # Errors
    ///
    /// Returns an error if the anchors cannot be refreshed.
    pub async fn refresh_symbol_anchors(&self) -> CoreResult<RefreshReport> {
        let rows: Vec<AnchorDbRow> = sqlx::query_as(
            "SELECT a.id AS anchor_id, s.id AS symbol_id, a.memory_id, s.repo_root,
                    s.file_path, s.qualified_name, s.kind, a.anchor_kind, a.anchor_hash,
                    s.body_hash, s.signature_hash, s.removed_at,
                    s.last_seen_commit AS last_commit
             FROM symbol_anchors a JOIN symbols s ON s.id = a.symbol_id
             ORDER BY a.id",
        )
        .fetch_all(self.pool())
        .await?;
        let now = Utc::now().to_rfc3339();
        let mut results = Vec::with_capacity(rows.len());
        for row in rows {
            let anchor_id = row.anchor_id;
            let mut status = self.checked_status(row).await?;
            // A re-anchor between the read and this write changes the hash the
            // verdict was computed from; retry against the current row.
            for attempt in 0..3 {
                let expected = status.anchor_hash.clone();
                if self
                    .write_verdict(anchor_id, &expected, &status, &now)
                    .await?
                {
                    break;
                }
                if attempt == 2 {
                    break;
                }
                match self.anchor_row(anchor_id).await? {
                    Some(row) => status = self.checked_status(row).await?,
                    None => break,
                }
            }
            results.push(status);
        }
        Ok(RefreshReport {
            checked: results.len(),
            rows: results,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn anchor_with_sentinel() -> (Db, i64) {
        let db = Db::connect_in_memory().await.expect("db");
        db.migrate().await.expect("migrate");
        sqlx::query(
            "INSERT INTO symbols
             (id, repo_root, file_path, lang, kind, qualified_name, start_byte, end_byte,
              start_line, end_line, content_hash, signature_hash, body_hash,
              last_seen_commit, removed_at)
             VALUES (1, '', 'a.rs', 'rust', 'function', 'f', 0, 1, 1, 1,
                     'content', 'signature', 'body', NULL, NULL)",
        )
        .execute(db.pool())
        .await
        .expect("symbol");
        let memory = db
            .save_memory(crate::SaveMemoryInput {
                project_id: None,
                project_name: None,
                kind: crate::MemoryKind::Note,
                title: "f".to_string(),
                content: "f runs.".to_string(),
                topic_key: None,
            })
            .await
            .expect("memory")
            .id;
        db.add_symbol_anchor(memory, 1, AnchorKind::Body)
            .await
            .expect("anchor");
        let anchor_id: i64 =
            sqlx::query_scalar("SELECT id FROM symbol_anchors WHERE symbol_id = 1")
                .fetch_one(db.pool())
                .await
                .expect("id");
        sqlx::query("UPDATE symbol_anchors SET staleness_state = 'stale' WHERE id = ?1")
            .bind(anchor_id)
            .execute(db.pool())
            .await
            .expect("sentinel");
        (db, anchor_id)
    }

    fn fresh_status(memory_id: Uuid) -> AnchorStatus {
        AnchorStatus {
            memory_id,
            symbol_id: Some(1),
            repo_root: String::new(),
            file_path: "a.rs".to_string(),
            qualified_name: "f".to_string(),
            kind: "function".to_string(),
            anchor_kind: "body".to_string(),
            anchor_hash: "body".to_string(),
            observed_hash: "body".to_string(),
            verdict: "fresh".to_string(),
            reason: None,
            commit: None,
        }
    }

    #[tokio::test]
    async fn a_verdict_is_only_written_for_the_hash_it_was_computed_from() {
        let (db, anchor_id) = anchor_with_sentinel().await;
        let memory_id: Uuid =
            sqlx::query_scalar("SELECT memory_id FROM symbol_anchors WHERE id = ?1")
                .bind(anchor_id)
                .fetch_one(db.pool())
                .await
                .expect("memory");
        let status = fresh_status(memory_id);

        assert!(
            !db.write_verdict(anchor_id, "another-hash", &status, "now")
                .await
                .expect("write")
        );
        let state: String =
            sqlx::query_scalar("SELECT staleness_state FROM symbol_anchors WHERE id = ?1")
                .bind(anchor_id)
                .fetch_one(db.pool())
                .await
                .expect("state");
        assert_eq!(state, "stale", "a re-anchored row keeps its verdict");

        assert!(
            db.write_verdict(anchor_id, "body", &status, "now")
                .await
                .expect("write")
        );
        let state: String =
            sqlx::query_scalar("SELECT staleness_state FROM symbol_anchors WHERE id = ?1")
                .bind(anchor_id)
                .fetch_one(db.pool())
                .await
                .expect("state");
        assert_eq!(state, "fresh");
    }
}
