//! Traces of failing `.agents/checks` rules: enough to see a rule that keeps
//! firing, deduplicated per file, and to surface the memory that explains it.

use crate::db::Db;
use crate::error::CoreResult;
use chrono::Utc;

/// One recorded failure row.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CheckFailure {
    pub check_id: String,
    pub file_path: String,
    pub failures: i64,
    pub last_seen: String,
}

impl Db {
    /// Counts the findings by rule and file. Repeat runs add up, so a rule
    /// that keeps failing stands out without storing every occurrence.
    ///
    /// # Errors
    ///
    /// Returns an error if the counts cannot be stored.
    pub async fn record_check_failures(&self, findings: &[(String, String)]) -> CoreResult<()> {
        let now = Utc::now();
        let mut tx = self.pool.begin().await?;
        for (check_id, file_path) in findings {
            sqlx::query(
                "INSERT INTO check_failures (check_id, file_path, failures, first_seen, last_seen)
                 VALUES (?1, ?2, 1, ?3, ?3)
                 ON CONFLICT(check_id, file_path) DO UPDATE SET
                   failures = check_failures.failures + 1,
                   last_seen = excluded.last_seen",
            )
            .bind(check_id)
            .bind(file_path)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// The memory anchored to `file_path` that best explains a failure there.
    ///
    /// # Errors
    ///
    /// Returns an error if the memory cannot be read.
    pub async fn memory_for_file(
        &self,
        repo_root: &std::path::Path,
        file_path: &str,
    ) -> CoreResult<Option<String>> {
        // Anchors are repository-relative: two repos can name the same file.
        let title: Option<(String,)> = sqlx::query_as(
            "SELECT m.title FROM memories m
             WHERE m.superseded_by IS NULL
               AND (
                 EXISTS (SELECT 1 FROM memory_anchors a
                         WHERE a.memory_id = m.id AND a.file_path = ?1 AND a.repo_root = ?2)
                 OR EXISTS (SELECT 1 FROM symbol_anchors sa
                            JOIN symbols s ON s.id = sa.symbol_id
                            WHERE sa.memory_id = m.id AND s.file_path = ?1
                              AND s.repo_root = ?2 AND s.removed_at IS NULL)
               )
             ORDER BY m.updated_at DESC LIMIT 1",
        )
        .bind(file_path)
        .bind(crate::db::memory_anchors::root_key(repo_root))
        .fetch_optional(self.pool())
        .await?;
        if let Some((title,)) = title {
            return Ok(Some(title));
        }
        // v0.2.0 stored the checkout argument as-is, often relative; re-key it
        // when that relative path still resolves to this checkout.
        let candidates: Vec<(String, String)> = sqlx::query_as(
            "SELECT m.title, a.repo_root FROM memories m
             JOIN memory_anchors a ON a.memory_id = m.id
             WHERE a.file_path = ?1 AND m.superseded_by IS NULL
             ORDER BY m.updated_at DESC LIMIT 20",
        )
        .bind(file_path)
        .fetch_all(self.pool())
        .await?;
        let canonical_root = repo_root.canonicalize().ok();
        for (title, stored) in candidates {
            if !stored.starts_with('/')
                && std::path::Path::new(&stored).canonicalize().ok() == canonical_root
            {
                return Ok(Some(title));
            }
        }
        Ok(None)
    }

    /// The rules that fail most often, newest first.
    ///
    /// # Errors
    ///
    /// Returns an error if the counts cannot be read.
    pub async fn frequent_check_failures(&self, limit: i64) -> CoreResult<Vec<CheckFailure>> {
        let rows: Vec<(String, String, i64, String)> = sqlx::query_as(
            "SELECT check_id, file_path, failures, last_seen FROM check_failures
             ORDER BY failures DESC, last_seen DESC LIMIT ?1",
        )
        .bind(limit)
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .into_iter()
            .map(|(check_id, file_path, failures, last_seen)| CheckFailure {
                check_id,
                file_path,
                failures,
                last_seen,
            })
            .collect())
    }
}
