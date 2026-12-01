//! Deterministic JSONL in the repository: one memory per line, keys in a
//! fixed order, LF endings and sorted by `(created_at, id)`, so a diff shows
//! exactly what changed. Project memories only; personal ones never leave.

use crate::db::Db;
use crate::error::{CoreError, CoreResult};
use crate::models::{MemoryKind, Project};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;
use uuid::Uuid;

/// File inside the project that holds the shared memories.
pub const JSONL_PATH: &str = ".saispace/memories.jsonl";

/// A row read from `memories` for the export.
type JsonlRow = (
    Uuid,
    MemoryKind,
    String,
    String,
    DateTime<Utc>,
    DateTime<Utc>,
    String,
    bool,
    Option<Uuid>,
);

/// One line. Field order is the declaration order, which is the diff order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JsonlMemory {
    pub id: Uuid,
    pub kind: MemoryKind,
    pub title: String,
    pub content: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic_key: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    /// Tombstone: the memory this row was replaced by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<Uuid>,
}

impl JsonlMemory {
    /// Kinds worth versioning with the code. Session chatter stays local.
    #[must_use]
    pub fn is_curated(kind: MemoryKind) -> bool {
        !matches!(kind, MemoryKind::SessionSummary | MemoryKind::Note)
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
pub struct JsonlReport {
    pub written: usize,
    pub added: usize,
    pub updated: usize,
    pub skipped: usize,
}

impl Db {
    /// Renders the project's curated memories as JSONL.
    ///
    /// # Errors
    ///
    /// Returns an error if the memories cannot be read.
    pub async fn memory_jsonl(&self, project_id: Uuid, include_notes: bool) -> CoreResult<String> {
        let rows: Vec<JsonlRow> = sqlx::query_as(
            "SELECT id, kind, title, content, created_at, updated_at,
                        COALESCE(topic_key, ''), pinned, superseded_by
                 FROM memories
                 WHERE project_id = ?1 AND scope = 'project'
                   AND id NOT IN (SELECT memory_id FROM memory_expiry WHERE expires_at <= ?2)
                 ORDER BY created_at, id",
        )
        .bind(project_id)
        .bind(Utc::now())
        .fetch_all(self.pool())
        .await?;
        let mut out = String::new();
        let mut count = 0;
        for (id, kind, title, content, created, updated, topic, pinned, superseded) in rows {
            if !include_notes && !JsonlMemory::is_curated(kind) {
                continue;
            }
            let line = JsonlMemory {
                id,
                kind,
                title,
                content,
                created_at: created,
                updated_at: updated,
                topic_key: (!topic.is_empty()).then_some(topic),
                pinned,
                superseded_by: superseded,
            };
            // Compact JSON keeps one memory on one line; serde writes fields
            // in declaration order, so two exports of the same data match.
            out.push_str(&serde_json::to_string(&line)?);
            out.push('\n');
            count += 1;
        }
        if count == 0 {
            return Ok(String::new());
        }
        Ok(out)
    }

    /// Merges a JSONL file into the project: upsert by id, never overwrite a
    /// newer local edit and never delete a memory the file does not mention.
    ///
    /// # Errors
    ///
    /// Returns an error if the file or the memories cannot be read or written.
    pub async fn import_memory_jsonl(
        &self,
        project_id: Uuid,
        project_name: &str,
        text: &str,
    ) -> CoreResult<JsonlReport> {
        let mut report = JsonlReport::default();
        let mut seen: HashSet<Uuid> = HashSet::new();
        // Superseded rows are applied after the whole file is in, or a
        // tombstone could point at a row that has not been inserted yet.
        let mut tombstones: Vec<(Uuid, Uuid)> = Vec::new();
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let entry: JsonlMemory = serde_json::from_str(line).map_err(|err| {
                CoreError::Validation(format!("line {}: invalid JSON: {err}", index + 1))
            })?;
            if !seen.insert(entry.id) {
                report.skipped += 1;
                continue;
            }
            let existing: Option<(DateTime<Utc>,)> =
                sqlx::query_as("SELECT updated_at FROM memories WHERE id = ?1")
                    .bind(entry.id)
                    .fetch_optional(self.pool())
                    .await?;
            match existing {
                Some((local,)) if local >= entry.updated_at => {
                    report.skipped += 1;
                    continue;
                }
                Some(_) => {
                    sqlx::query(
                        "UPDATE memories SET kind = ?2, title = ?3, content = ?4,
                               topic_key = ?5, pinned = ?6, updated_at = ?7
                         WHERE id = ?1",
                    )
                    .bind(entry.id)
                    .bind(entry.kind)
                    .bind(&entry.title)
                    .bind(&entry.content)
                    .bind(entry.topic_key.as_deref().unwrap_or(""))
                    .bind(entry.pinned)
                    .bind(entry.updated_at)
                    .execute(self.pool())
                    .await?;
                    report.updated += 1;
                }
                None => {
                    sqlx::query(
                        "INSERT INTO memories
                           (id, project_id, project_name, kind, title, content, topic_key,
                            pinned, created_at, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    )
                    .bind(entry.id)
                    .bind(project_id)
                    .bind(project_name)
                    .bind(entry.kind)
                    .bind(&entry.title)
                    .bind(&entry.content)
                    .bind(entry.topic_key.as_deref().unwrap_or(""))
                    .bind(entry.pinned)
                    .bind(entry.created_at)
                    .bind(entry.updated_at)
                    .execute(self.pool())
                    .await?;
                    report.added += 1;
                }
            }
            if let Some(target) = entry.superseded_by {
                tombstones.push((entry.id, target));
            }
            report.written += 1;
        }
        for (id, target) in tombstones {
            sqlx::query(
                "UPDATE memories SET superseded_by = ?2
                 WHERE id = ?1 AND EXISTS (SELECT 1 FROM memories WHERE id = ?2)",
            )
            .bind(id)
            .bind(target)
            .execute(self.pool())
            .await?;
        }
        Ok(report)
    }
}

/// Writes `text` to `path` only when it changes, and never partially.
///
/// # Errors
///
/// Returns an error if the file cannot be written or renamed.
pub fn write_if_changed(path: &Path, text: &str) -> CoreResult<bool> {
    if std::fs::read_to_string(path).is_ok_and(|current| current == text) {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| CoreError::Validation(format!("{}: {e}", parent.display())))?;
    }
    let tmp = path.with_extension("jsonl.tmp");
    std::fs::write(&tmp, text)
        .map_err(|e| CoreError::Validation(format!("{}: {e}", tmp.display())))?;
    std::fs::rename(&tmp, path)
        .map_err(|e| CoreError::Validation(format!("{}: {e}", path.display())))?;
    Ok(true)
}

/// The repo file for a project.
#[must_use]
pub fn jsonl_path(project: &Project) -> std::path::PathBuf {
    Path::new(&project.path).join(JSONL_PATH)
}
