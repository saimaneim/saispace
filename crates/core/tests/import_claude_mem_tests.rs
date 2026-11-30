//! `import_claude_mem` against a database shaped like claude-mem's own
//! (columns from `SessionStore.ts`, including later additions).

use saispace_core::db::import_claude_mem::ClaudeMemImportOptions;
use saispace_core::{CreateProjectInput, Db, MemoryKind};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::path::{Path, PathBuf};

const CLAUDE_MEM_SCHEMA: &str = r#"
CREATE TABLE sdk_sessions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    content_session_id TEXT NOT NULL,
    memory_session_id TEXT UNIQUE,
    project TEXT NOT NULL,
    started_at TEXT NOT NULL,
    started_at_epoch INTEGER NOT NULL,
    status TEXT NOT NULL DEFAULT 'active'
);
CREATE TABLE observations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    memory_session_id TEXT NOT NULL,
    project TEXT NOT NULL,
    text TEXT,
    type TEXT NOT NULL,
    title TEXT,
    subtitle TEXT,
    facts TEXT,
    narrative TEXT,
    concepts TEXT,
    files_read TEXT,
    files_modified TEXT,
    merged_into_project TEXT,
    created_at TEXT NOT NULL,
    created_at_epoch INTEGER NOT NULL
);
CREATE TABLE session_summaries (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    memory_session_id TEXT NOT NULL,
    project TEXT NOT NULL,
    request TEXT,
    investigated TEXT,
    learned TEXT,
    completed TEXT,
    next_steps TEXT,
    files_read TEXT,
    files_edited TEXT,
    notes TEXT,
    created_at TEXT NOT NULL,
    created_at_epoch INTEGER NOT NULL
);
INSERT INTO observations (memory_session_id, project, type, title, subtitle, facts, narrative, concepts, files_read, files_modified, merged_into_project, created_at, created_at_epoch) VALUES
    ('m-1', 'alpha', 'decision', 'Use SQLite in WAL mode', 'Several readers at once', '["WAL lets the app read while agents write"]', 'Chose SQLite with WAL for local-first storage.', '["sqlite","storage"]', '["src/db.rs"]', '[]', NULL, '2026-11-20T10:00:00.000Z', 1763632800000),
    ('m-1', 'alpha', 'bugfix', 'Token leaked in a log', NULL, NULL, 'Logged GITHUB_TOKEN=ghp_abcdefghijklmnopqrstuvwxyz0123456789 by mistake.', NULL, NULL, '["src/log.rs"]', NULL, '2026-11-21T10:00:00.000Z', 1763719200000),
    ('m-2', 'old-name', 'feature', 'Moved under the new project', NULL, NULL, 'Project renamed.', NULL, NULL, NULL, 'Alpha', '2026-11-22T10:00:00.000Z', 1763805600000),
    ('m-3', 'beta', 'discovery', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, '2026-11-23T10:00:00.000Z', 1763892000000);
INSERT INTO session_summaries (memory_session_id, project, request, investigated, learned, completed, next_steps, files_read, files_edited, notes, created_at, created_at_epoch) VALUES
    ('m-1', 'alpha', 'Ship the importer', 'How claude-mem stores rows', 'Epoch is in milliseconds', 'Importer and tests', 'Release it', '["src/import.rs"]', '["src/import.rs"]', NULL, '2026-11-24T10:00:00.000Z', 1763978400000);
"#;

async fn fixture(dir: &Path) -> PathBuf {
    let path = dir.join("claude-mem.db");
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&path)
                .create_if_missing(true),
        )
        .await
        .expect("fixture db");
    sqlx::raw_sql(CLAUDE_MEM_SCHEMA)
        .execute(&pool)
        .await
        .expect("schema");
    pool.close().await;
    path
}

#[tokio::test]
async fn imports_observations_and_summaries_once_with_secrets_redacted() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = fixture(dir.path()).await;
    let db = Db::open(&dir.path().join("s.db")).await.expect("db");
    let alpha = db
        .create_project(CreateProjectInput {
            name: "alpha".into(),
            path: dir.path().join("alpha").display().to_string(),
        })
        .await
        .expect("project");

    let report = db
        .import_claude_mem(&source, &ClaudeMemImportOptions::default())
        .await
        .expect("import");
    assert_eq!(report.read, 5, "{report:?}");
    assert_eq!(report.imported, 4, "{report:?}");
    assert_eq!(report.redacted, 1, "{report:?}");
    assert_eq!(report.linked_to_projects, 4, "{report:?}");
    assert!(
        report.skipped.iter().any(|s| s.contains("observation #4")),
        "the row with no title or text is skipped: {report:?}"
    );

    let memories = db.project_memories(alpha.id, 50).await.expect("memories");
    let wal = memories
        .iter()
        .find(|m| m.title == "Use SQLite in WAL mode")
        .expect("decision");
    assert_eq!(wal.kind, MemoryKind::Decision);
    assert!(
        wal.content.contains("Several readers at once"),
        "{}",
        wal.content
    );
    assert!(
        wal.content.contains("Chose SQLite with WAL"),
        "{}",
        wal.content
    );
    assert!(
        wal.content.contains("- WAL lets the app read"),
        "{}",
        wal.content
    );
    assert!(
        wal.content.contains("Files read: src/db.rs"),
        "{}",
        wal.content
    );
    assert_eq!(
        wal.created_at.to_rfc3339(),
        "2026-11-20T10:00:00+00:00",
        "keeps the original date"
    );

    let leak = memories
        .iter()
        .find(|m| m.title == "Token leaked in a log")
        .expect("bugfix");
    assert!(!leak.content.contains("ghp_"), "{}", leak.content);

    assert!(
        memories
            .iter()
            .any(|m| m.title == "Moved under the new project"),
        "merged_into_project wins over the old name"
    );
    let summary = memories
        .iter()
        .find(|m| m.kind == MemoryKind::SessionSummary)
        .expect("summary");
    assert!(summary.content.contains("Goal: Ship the importer"));
    assert!(summary.content.contains("Next steps: Release it"));

    let again = db
        .import_claude_mem(&source, &ClaudeMemImportOptions::default())
        .await
        .expect("again");
    assert_eq!(again.imported, 0, "{again:?}");
    assert_eq!(again.omitted, 4, "{again:?}");
}

#[tokio::test]
async fn dry_run_and_project_filter_write_nothing_else() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = fixture(dir.path()).await;
    let db = Db::open(&dir.path().join("s.db")).await.expect("db");

    let dry = db
        .import_claude_mem(
            &source,
            &ClaudeMemImportOptions {
                project: Some("BETA".into()),
                dry_run: true,
            },
        )
        .await
        .expect("dry run");
    assert!(dry.dry_run);
    assert_eq!(dry.read, 1, "{dry:?}");
    let stored: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM memories")
        .fetch_one(db.pool())
        .await
        .expect("count");
    assert_eq!(stored, 0);

    let missing = db
        .import_claude_mem(
            &dir.path().join("nope.db"),
            &ClaudeMemImportOptions::default(),
        )
        .await;
    assert!(missing.is_err());

    let odd_path = dir.path().join("odd.db");
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&odd_path)
                .create_if_missing(true),
        )
        .await
        .expect("odd db");
    sqlx::raw_sql("CREATE TABLE observations (title TEXT);")
        .execute(&pool)
        .await
        .expect("odd table");
    pool.close().await;

    let odd_report = db
        .import_claude_mem(&odd_path, &ClaudeMemImportOptions::default())
        .await
        .expect("odd report");
    assert_eq!(odd_report.read, 0);
    assert!(
        odd_report
            .skipped
            .iter()
            .any(|s| s == "observations has no id column"),
        "{odd_report:?}"
    );
    assert!(
        odd_report
            .skipped
            .iter()
            .any(|s| s == "no session_summaries table"),
        "{odd_report:?}"
    );
}
