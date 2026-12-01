use saispace_core::db::import::EngramImportOptions;
use saispace_core::{CreateProjectInput, Db, MemoryKind};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::path::{Path, PathBuf};

const ENGRAM_SCHEMA: &str = r"
CREATE TABLE sessions (
    id TEXT PRIMARY KEY,
    project TEXT NOT NULL,
    directory TEXT NOT NULL,
    started_at TEXT NOT NULL DEFAULT (datetime('now')),
    ended_at TEXT,
    summary TEXT
);
CREATE TABLE observations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id TEXT NOT NULL,
    type TEXT NOT NULL,
    title TEXT NOT NULL,
    content TEXT NOT NULL,
    project TEXT,
    scope TEXT NOT NULL DEFAULT 'project',
    topic_key TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    deleted_at TEXT
);
INSERT INTO sessions (id, project, directory, started_at, ended_at, summary) VALUES
    ('s-1', 'Alpha', '/tmp/alpha', '2026-11-01 10:00:00', '2026-11-01 11:00:00', '## Goal\nShip the importer'),
    ('s-2', 'beta', '/tmp/beta', '2026-11-02 10:00:00', NULL, NULL),
    ('s-3', 'Alpha', '/tmp/alpha', '2026-11-03 10:00:00', '2026-11-03 11:00:00', '## Goal\nShip the tests');
INSERT INTO observations (session_id, type, title, content, project, scope, topic_key, created_at, updated_at, deleted_at) VALUES
    ('s-1', 'decision', 'Use SQLite', 'Local first, no cloud', 'alpha', 'project', 'storage-choice', '2026-11-01 10:05:00', '2026-11-01 10:06:00', NULL),
    ('s-1', 'bugfix', 'Leaked token', 'export GITHUB_TOKEN=ghp_abcdefghijklmnopqrstuvwxyz0123456789', 'alpha', 'project', NULL, '2026-11-01 10:07:00', '2026-11-01 10:07:00', NULL),
    ('s-1', 'weird-type', 'Odd note', 'falls back to note', 'Beta', 'project', NULL, '2026-11-01 10:08:00', '2026-11-01 10:08:00', NULL),
    ('s-1', 'session_summary', 'Session summary: alpha', 'Accomplished: fixture', 'alpha', 'project', NULL, '2026-11-01 10:09:00', '2026-11-01 10:09:00', NULL),
    ('s-1', 'preference', 'Global rule', 'Answer in Spanish', NULL, 'personal', NULL, '2026-11-01 10:10:00', '2026-11-01 10:10:00', NULL),
    ('s-1', 'decision', 'Deleted one', 'gone', 'alpha', 'project', NULL, '2026-11-01 10:11:00', '2026-11-01 10:11:00', '2026-11-02 00:00:00');
";

async fn engram_fixture(dir: &Path) -> PathBuf {
    let path = dir.join("engram.db");
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&path)
                .create_if_missing(true),
        )
        .await
        .unwrap();
    sqlx::raw_sql(ENGRAM_SCHEMA).execute(&pool).await.unwrap();
    pool.close().await;
    path
}

async fn setup() -> (tempfile::TempDir, Db, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let engram = engram_fixture(dir.path()).await;
    let db = Db::open(&dir.path().join("s.db")).await.unwrap();
    (dir, db, engram)
}

async fn memory_count(db: &Db) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM memories")
        .fetch_one(db.pool())
        .await
        .unwrap()
}

fn options(project: Option<&str>, dry_run: bool) -> EngramImportOptions {
    EngramImportOptions {
        project: project.map(str::to_string),
        dry_run,
    }
}

#[tokio::test]
async fn dry_run_reports_without_writing() {
    let (_dir, db, engram) = setup().await;
    let before = std::fs::read(&engram).unwrap();

    let report = db
        .import_engram(&engram, &options(None, true))
        .await
        .unwrap();

    assert!(report.dry_run);
    assert_eq!(report.read, 6);
    assert_eq!(report.imported, 6);
    assert_eq!(report.redacted, 1);
    assert_eq!(memory_count(&db).await, 0);
    assert_eq!(std::fs::read(&engram).unwrap(), before);
}

#[tokio::test]
async fn imports_observations_and_sessions_and_redacts_secrets() {
    let (_dir, db, engram) = setup().await;
    db.create_project(CreateProjectInput {
        name: "alpha".to_string(),
        path: "/tmp/alpha".to_string(),
    })
    .await
    .unwrap();

    let report = db
        .import_engram(&engram, &options(None, false))
        .await
        .unwrap();

    assert_eq!(report.imported, 6, "{report:?}");
    assert_eq!(report.omitted, 0);
    assert_eq!(report.redacted, 1);
    assert_eq!(report.linked_to_projects, 4);
    assert_eq!(memory_count(&db).await, 6);

    let leaked: String =
        sqlx::query_scalar("SELECT content FROM memories WHERE title = 'Leaked token'")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert!(!leaked.contains("ghp_"), "{leaked}");

    let (kind, topic): (MemoryKind, String) =
        sqlx::query_as("SELECT kind, topic_key FROM memories WHERE content LIKE '## Goal%'")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(kind, MemoryKind::SessionSummary);
    assert_eq!(topic, "engram-session-s-3");

    let duplicated: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM memories WHERE content LIKE '%Ship the importer%'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(
        duplicated, 0,
        "s-1 already has a session_summary observation"
    );

    let odd: MemoryKind = sqlx::query_scalar("SELECT kind FROM memories WHERE title = 'Odd note'")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(odd, MemoryKind::Note);

    let created: String =
        sqlx::query_scalar("SELECT created_at FROM memories WHERE title = 'Use SQLite'")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert!(created.starts_with("2026-11-01"), "{created}");
}

#[tokio::test]
async fn second_run_imports_nothing() {
    let (_dir, db, engram) = setup().await;
    db.import_engram(&engram, &options(None, false))
        .await
        .unwrap();

    let again = db
        .import_engram(&engram, &options(None, false))
        .await
        .unwrap();

    assert_eq!(again.imported, 0, "{again:?}");
    assert_eq!(again.omitted, 6);
    assert_eq!(again.redacted, 0);
    assert_eq!(memory_count(&db).await, 6);
}

#[tokio::test]
async fn project_filter_is_case_insensitive() {
    let (_dir, db, engram) = setup().await;

    let report = db
        .import_engram(&engram, &options(Some("ALPHA"), false))
        .await
        .unwrap();

    assert_eq!(report.read, 4, "{report:?}");
    assert_eq!(report.imported, 4);
    assert_eq!(memory_count(&db).await, 4);

    let spellings: Vec<String> = sqlx::query_scalar("SELECT DISTINCT project_name FROM memories")
        .fetch_all(db.pool())
        .await
        .unwrap();
    assert_eq!(spellings, vec!["Alpha".to_string()]);
}

#[tokio::test]
async fn missing_database_is_an_error_and_is_not_created() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("s.db")).await.unwrap();
    let missing = dir.path().join("nope.db");

    assert!(
        db.import_engram(&missing, &options(None, true))
            .await
            .is_err()
    );
    assert!(!missing.exists());
}

async fn engram_exec(engram: &Path, sql: &str) {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(engram))
        .await
        .unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_string()))
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;
}

#[tokio::test]
async fn undated_source_rows_never_replace_a_stored_memory() {
    let (_dir, db, engram) = setup().await;
    db.import_engram(&engram, &options(None, false))
        .await
        .unwrap();
    sqlx::query("UPDATE memories SET content = 'edited locally' WHERE title = 'Use SQLite'")
        .execute(db.pool())
        .await
        .unwrap();
    engram_exec(
        &engram,
        "UPDATE observations SET content = 'old engram text', created_at = 'unknown',
         updated_at = 'unknown' WHERE title = 'Use SQLite'",
    )
    .await;

    let report = db
        .import_engram(&engram, &options(None, false))
        .await
        .unwrap();

    assert_eq!(report.imported, 0, "{report:?}");
    let content: String =
        sqlx::query_scalar("SELECT content FROM memories WHERE title = 'Use SQLite'")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(content, "edited locally");
}

#[tokio::test]
async fn conditional_save_keeps_a_newer_stored_row() {
    use chrono::{Duration, Utc};
    use saispace_core::SaveMemoryInput;
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("s.db")).await.unwrap();
    let input = |content: &str| SaveMemoryInput {
        project_id: None,
        project_name: Some("alpha".to_string()),
        kind: MemoryKind::Decision,
        title: "Storage".to_string(),
        content: content.to_string(),
        topic_key: Some("storage".to_string()),
    };
    let now = Utc::now();
    db.save_memory_at(input("newer"), now, None).await.unwrap();

    let older = db
        .save_memory_if_newer(input("older"), Some(now - Duration::days(1)), None)
        .await
        .unwrap();
    assert!(older.is_none());
    let later = db
        .save_memory_if_newer(input("later"), Some(now + Duration::seconds(1)), None)
        .await
        .unwrap();
    assert_eq!(later.map(|m| m.content), Some("later".to_string()));

    let undated = db
        .save_memory_if_newer(input("undated"), None, None)
        .await
        .unwrap();
    assert!(
        undated.is_none(),
        "an undated row never overwrites a stored one"
    );
    let fresh = SaveMemoryInput {
        topic_key: Some("fresh".to_string()),
        ..input("undated")
    };
    assert!(
        db.save_memory_if_newer(fresh, None, None)
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn invalid_newest_observation_does_not_hide_an_older_valid_one() {
    let (_dir, db, engram) = setup().await;
    engram_exec(
        &engram,
        "INSERT INTO observations (session_id, type, title, content, project, scope, topic_key,
         created_at, updated_at) VALUES ('s-3', 'decision', '   ', 'blank title', 'alpha',
         'project', 'storage-choice', '2026-11-03 10:05:00', '2026-11-03 10:06:00')",
    )
    .await;

    let report = db
        .import_engram(&engram, &options(None, false))
        .await
        .unwrap();

    let content: String =
        sqlx::query_scalar("SELECT content FROM memories WHERE title = 'Use SQLite'")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(content, "Local first, no cloud", "{report:?}");
    assert!(
        report.skipped.iter().any(|s| s.contains("no title")),
        "{report:?}"
    );
}
