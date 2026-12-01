//! Imports a claude-mem database (`~/.claude-mem/claude-mem.db`) into
//! saispace memory: observations become memories of their kind and session
//! summaries become `session_summary` memories. The source is opened
//! read-only and never written; re-running the import is a no-op.
//!
//! claude-mem has changed its schema many times, so every column except the
//! row id is optional and read only when present.

use crate::db::Db;
use crate::db::import::{
    Candidate, ImportReport, column_or_null, non_empty, open_read_only, parse_optional_time,
    table_columns,
};
use crate::error::CoreResult;
use crate::models::MemoryKind;
use chrono::{DateTime, TimeZone, Utc};
use sqlx::SqlitePool;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct ClaudeMemImportOptions {
    /// Only rows whose claude-mem project matches this name (case-insensitive).
    pub project: Option<String>,
    /// Compute the report without writing anything to saispace.
    pub dry_run: bool,
}

/// `$CLAUDE_MEM_DATA_DIR/claude-mem.db`, else `~/.claude-mem/claude-mem.db`.
#[must_use]
pub fn default_claude_mem_path(home: Option<&Path>) -> Option<PathBuf> {
    std::env::var_os("CLAUDE_MEM_DATA_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.map(|h| h.join(".claude-mem")))
        .map(|dir| dir.join("claude-mem.db"))
}

#[derive(sqlx::FromRow)]
struct Observation {
    id: i64,
    kind: Option<String>,
    title: Option<String>,
    subtitle: Option<String>,
    narrative: Option<String>,
    text: Option<String>,
    facts: Option<String>,
    concepts: Option<String>,
    files_read: Option<String>,
    files_modified: Option<String>,
    project: Option<String>,
    merged_into_project: Option<String>,
    created_at: Option<String>,
    created_at_epoch: Option<i64>,
}

#[derive(sqlx::FromRow)]
struct Summary {
    id: i64,
    request: Option<String>,
    investigated: Option<String>,
    learned: Option<String>,
    completed: Option<String>,
    next_steps: Option<String>,
    notes: Option<String>,
    files_read: Option<String>,
    files_edited: Option<String>,
    project: Option<String>,
    merged_into_project: Option<String>,
    created_at: Option<String>,
    created_at_epoch: Option<i64>,
}

async fn select_all(
    source: &SqlitePool,
    table: &str,
    fields: &[&str],
    skipped: &mut Vec<String>,
) -> CoreResult<Option<String>> {
    let columns = table_columns(source, table).await?;
    if columns.is_empty() {
        skipped.push(format!("no {table} table"));
        return Ok(None);
    }
    if !columns.contains("id") {
        skipped.push(format!("{table} has no id column"));
        return Ok(None);
    }
    let fields = fields
        .iter()
        .map(|field| match *field {
            "kind" => column_or_null(&columns, "type", "kind"),
            other => column_or_null(&columns, other, other),
        })
        .collect::<Vec<_>>()
        .join(", ");
    let live = if columns.contains("deleted_at") {
        " WHERE deleted_at IS NULL"
    } else {
        ""
    };
    Ok(Some(format!(
        "SELECT id, {fields} FROM {table}{live} ORDER BY id"
    )))
}

async fn read_observations(
    source: &SqlitePool,
    skipped: &mut Vec<String>,
) -> CoreResult<Vec<Observation>> {
    let fields = [
        "kind",
        "title",
        "subtitle",
        "narrative",
        "text",
        "facts",
        "concepts",
        "files_read",
        "files_modified",
        "project",
        "merged_into_project",
        "created_at",
        "created_at_epoch",
    ];
    let Some(sql) = select_all(source, "observations", &fields, skipped).await? else {
        return Ok(Vec::new());
    };
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
        .fetch_all(source)
        .await?)
}

async fn read_summaries(
    source: &SqlitePool,
    skipped: &mut Vec<String>,
) -> CoreResult<Vec<Summary>> {
    let fields = [
        "request",
        "investigated",
        "learned",
        "completed",
        "next_steps",
        "notes",
        "files_read",
        "files_edited",
        "project",
        "merged_into_project",
        "created_at",
        "created_at_epoch",
    ];
    let Some(sql) = select_all(source, "session_summaries", &fields, skipped).await? else {
        return Ok(Vec::new());
    };
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
        .fetch_all(source)
        .await?)
}

/// A JSON array of strings as a list; any other text as itself.
fn list(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw.map(str::trim).filter(|r| !r.is_empty()) else {
        return Vec::new();
    };
    match serde_json::from_str::<Vec<serde_json::Value>>(raw) {
        Ok(items) => items
            .into_iter()
            .filter_map(|item| match item {
                serde_json::Value::String(s) => Some(s),
                serde_json::Value::Null => None,
                other => Some(other.to_string()),
            })
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
        Err(_) => vec![raw.to_string()],
    }
}

/// `created_at` (ISO 8601), else `created_at_epoch` (milliseconds; seconds
/// for old rows).
fn timestamp(iso: Option<&str>, epoch: Option<i64>) -> Option<DateTime<Utc>> {
    parse_optional_time(iso).or_else(|| {
        let epoch = epoch.filter(|&e| e > 0)?;
        let millis = if epoch < 100_000_000_000 {
            epoch.checked_mul(1000)?
        } else {
            epoch
        };
        Utc.timestamp_millis_opt(millis).single()
    })
}

/// The project a row belongs to after claude-mem merged projects.
fn project(merged_into: Option<String>, project: Option<String>) -> Option<String> {
    non_empty(merged_into).or_else(|| non_empty(project))
}

fn kind(raw: Option<&str>) -> MemoryKind {
    match raw.map(str::trim).map(str::to_lowercase).as_deref() {
        Some("decision") => MemoryKind::Decision,
        Some("bugfix" | "bug" | "fix") => MemoryKind::Bugfix,
        Some("discovery") => MemoryKind::Discovery,
        Some(other) => MemoryKind::parse(other).unwrap_or(MemoryKind::Note),
        None => MemoryKind::Note,
    }
}

fn push_list(out: &mut String, label: &str, items: &[String]) {
    if !items.is_empty() {
        let _ = writeln!(out, "{label}: {}", items.join(", "));
    }
}

fn observation_candidate(row: Observation) -> Candidate {
    let title_text = non_empty(row.title);
    let subtitle_text = non_empty(row.subtitle);
    let primary_body = non_empty(row.narrative).or_else(|| non_empty(row.text));
    let body = match (&title_text, &subtitle_text, primary_body) {
        (Some(t), Some(sub), Some(b)) if sub != t && sub != &b => format!("{sub}\n\n{b}"),
        (_, _, Some(b)) => b,
        (_, Some(sub), None) => sub.clone(),
        (_, None, None) => String::new(),
    };
    let mut content = String::new();
    if !body.is_empty() {
        let _ = writeln!(content, "{body}");
    }
    let facts = list(row.facts.as_deref());
    if !facts.is_empty() {
        content.push_str("\nFacts:\n");
        for fact in &facts {
            let _ = writeln!(content, "- {fact}");
        }
    }
    if !facts.is_empty() || !body.is_empty() {
        content.push('\n');
    }
    push_list(&mut content, "Files read", &list(row.files_read.as_deref()));
    push_list(
        &mut content,
        "Files modified",
        &list(row.files_modified.as_deref()),
    );
    push_list(&mut content, "Concepts", &list(row.concepts.as_deref()));

    let title = title_text
        .or(subtitle_text)
        .or_else(|| body.lines().next().map(str::to_string))
        .unwrap_or_default();
    let at = timestamp(row.created_at.as_deref(), row.created_at_epoch);
    Candidate {
        source: format!("observation #{}", row.id),
        kind: kind(row.kind.as_deref()),
        title,
        content,
        project: project(row.merged_into_project, row.project),
        topic_key: format!("claude-mem-obs-{}", row.id),
        created_at: at,
        updated_at: at,
        triggers: Vec::new(),
    }
}

fn summary_candidate(row: Summary) -> Candidate {
    let mut content = String::new();
    let sections = [
        ("Goal", row.request),
        ("Discoveries", row.investigated),
        ("Learned", row.learned),
        ("Accomplished", row.completed),
        ("Next steps", row.next_steps),
        ("Notes", row.notes),
    ];
    for (label, text) in sections {
        if let Some(text) = non_empty(text) {
            let _ = writeln!(content, "{label}: {text}");
        }
    }
    push_list(&mut content, "Files read", &list(row.files_read.as_deref()));
    push_list(
        &mut content,
        "Files edited",
        &list(row.files_edited.as_deref()),
    );

    let at = timestamp(row.created_at.as_deref(), row.created_at_epoch);
    let project = project(row.merged_into_project, row.project);
    let title = match (&project, at) {
        (Some(p), Some(at)) => format!("Session summary: {p} · {}", at.format("%Y-%m-%d")),
        (Some(p), None) => format!("Session summary: {p}"),
        (None, Some(at)) => format!("Session summary · {}", at.format("%Y-%m-%d")),
        (None, None) => "Session summary".to_string(),
    };
    Candidate {
        source: format!("summary #{}", row.id),
        kind: MemoryKind::SessionSummary,
        title,
        content,
        project,
        topic_key: format!("claude-mem-summary-{}", row.id),
        created_at: at,
        updated_at: at,
        triggers: Vec::new(),
    }
}

impl Db {
    /// # Errors
    ///
    /// Returns an error if the claude-mem database cannot be opened or read,
    /// or saispace cannot be queried.
    pub async fn import_claude_mem(
        &self,
        source_db: &Path,
        options: &ClaudeMemImportOptions,
    ) -> CoreResult<ImportReport> {
        let mut report = ImportReport {
            dry_run: options.dry_run,
            ..ImportReport::default()
        };
        let source = open_read_only(source_db, "claude-mem").await?;
        let observations = read_observations(&source, &mut report.skipped).await;
        let summaries = read_summaries(&source, &mut report.skipped).await;
        source.close().await;

        let candidates = observations?
            .into_iter()
            .map(observation_candidate)
            .chain(summaries?.into_iter().map(summary_candidate))
            .collect();
        self.import_candidates(candidates, options.project.as_deref(), report)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::{kind, list, timestamp};
    use crate::models::MemoryKind;

    #[test]
    fn json_arrays_become_lists_and_plain_text_stays() {
        assert_eq!(list(Some(r#"["a.rs", "", "b.rs"]"#)), ["a.rs", "b.rs"]);
        assert_eq!(list(Some("src/main.rs")), ["src/main.rs"]);
        assert_eq!(list(Some("  ")), Vec::<String>::new());
    }

    #[test]
    fn epoch_in_seconds_or_milliseconds_gives_the_same_instant() {
        let ms = timestamp(None, Some(1_764_500_000_000)).expect("ms");
        let s = timestamp(None, Some(1_764_500_000)).expect("s");
        assert_eq!(ms, s);
        let iso = timestamp(Some("2026-11-30T10:00:00.000Z"), Some(0)).expect("iso");
        assert_eq!(iso.to_rfc3339(), "2026-11-30T10:00:00+00:00");
        assert!(timestamp(None, Some(0)).is_none());
        assert!(timestamp(Some("bad"), Some(-1)).is_none());
    }

    #[test]
    fn unknown_types_become_notes() {
        assert_eq!(kind(Some("bugfix")), MemoryKind::Bugfix);
        assert_eq!(kind(Some("feature")), MemoryKind::Note);
        assert_eq!(kind(None), MemoryKind::Note);
    }

    #[test]
    fn observation_preserves_distinct_subtitle_without_duplicating() {
        let row = |title: Option<&str>, subtitle: Option<&str>, narrative: Option<&str>| {
            super::Observation {
                id: 1,
                kind: Some("decision".into()),
                title: title.map(str::to_string),
                subtitle: subtitle.map(str::to_string),
                narrative: narrative.map(str::to_string),
                text: None,
                facts: None,
                concepts: None,
                files_read: None,
                files_modified: None,
                project: Some("alpha".into()),
                merged_into_project: None,
                created_at: None,
                created_at_epoch: None,
            }
        };
        let distinct = super::observation_candidate(row(Some("Title"), Some("Sub"), Some("Body")));
        assert_eq!(distinct.title, "Title");
        assert_eq!(distinct.content, "Sub\n\nBody\n\n");

        let same_as_title =
            super::observation_candidate(row(Some("Title"), Some("Title"), Some("Body")));
        assert_eq!(same_as_title.content, "Body\n\n");

        let no_title = super::observation_candidate(row(None, Some("Sub"), Some("Body")));
        assert_eq!(no_title.title, "Sub");
        assert_eq!(no_title.content, "Body\n\n");
    }
}
