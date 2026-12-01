use saispace_core::Db;
use saispace_core::models::{CreateProjectInput, MemoryKind, SaveMemoryInput};
use uuid::Uuid;

async fn project(db: &Db) -> Uuid {
    db.create_project(CreateProjectInput {
        name: "app".to_string(),
        path: "/nonexistent/app".to_string(),
    })
    .await
    .expect("project")
    .id
}

async fn save(db: &Db, project_id: Uuid, title: &str, kind: MemoryKind) -> Uuid {
    db.save_memory(SaveMemoryInput {
        project_id: Some(project_id),
        project_name: None,
        kind,
        title: title.to_string(),
        content: format!("Body of {title}"),
        topic_key: None,
    })
    .await
    .expect("save")
    .id
}

#[tokio::test]
async fn the_export_is_deterministic_and_skips_session_noise() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("a.db")).await.expect("db");
    let project_id = project(&db).await;
    save(&db, project_id, "Uses WAL", MemoryKind::Decision).await;
    save(&db, project_id, "Retry backoff", MemoryKind::Bugfix).await;
    save(&db, project_id, "Chatter", MemoryKind::SessionSummary).await;

    let first = db.memory_jsonl(project_id, false).await.expect("export");
    let second = db.memory_jsonl(project_id, false).await.expect("export");
    assert_eq!(first, second, "two exports of the same data must match");
    assert_eq!(first.lines().count(), 2, "{first}");
    assert!(!first.contains("Chatter"));

    // One memory per line, LF, and the same bytes for the same rows.
    assert!(first.ends_with('\n'));
    assert!(!first.contains("\n\n"));
    let all = db.memory_jsonl(project_id, true).await.expect("all");
    assert!(all.contains("Chatter"));
}

#[tokio::test]
async fn import_is_idempotent_and_never_overwrites_a_newer_local_edit() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = Db::open(&dir.path().join("a.db")).await.expect("db");
    let project_id = project(&source).await;
    let id = save(&source, project_id, "Uses WAL", MemoryKind::Decision).await;
    let text = source
        .memory_jsonl(project_id, false)
        .await
        .expect("export");

    let target = Db::open(&dir.path().join("b.db")).await.expect("db");
    let target_project = target
        .create_project(CreateProjectInput {
            name: "app".to_string(),
            path: "/nonexistent/app".to_string(),
        })
        .await
        .expect("project")
        .id;
    let report = target
        .import_memory_jsonl(target_project, "app", &text, false)
        .await
        .expect("import");
    assert_eq!(report.added, 1);
    let again = target
        .import_memory_jsonl(target_project, "app", &text, false)
        .await
        .expect("import again");
    assert_eq!(again.added, 0, "second import must not duplicate");
    assert_eq!(again.skipped, 1);

    // A local edit newer than the file wins.
    target
        .update_memory(
            id,
            saispace_core::UpdateMemoryInput {
                title: Some("Uses WAL, edited here".to_string()),
                ..Default::default()
            },
        )
        .await
        .expect("edit");
    let after = target
        .import_memory_jsonl(target_project, "app", &text, false)
        .await
        .expect("import");
    assert_eq!(after.updated, 0, "the newer local edit was overwritten");
    let memory = target.get_memory(id).await.expect("memory");
    assert_eq!(memory.title, "Uses WAL, edited here");
}

#[tokio::test]
async fn tombstones_travel_so_a_replacement_is_not_lost() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("a.db")).await.expect("db");
    let project_id = project(&db).await;
    let old = save(&db, project_id, "Old rule", MemoryKind::Decision).await;
    let new = save(&db, project_id, "New rule", MemoryKind::Decision).await;
    db.supersede_memory(old, new).await.expect("supersede");

    let text = db.memory_jsonl(project_id, false).await.expect("export");
    assert!(text.contains("superseded_by"), "{text}");

    let target = Db::open(&dir.path().join("b.db")).await.expect("db");
    let target_project = target
        .create_project(CreateProjectInput {
            name: "app".to_string(),
            path: "/nonexistent/app".to_string(),
        })
        .await
        .expect("project")
        .id;
    target
        .import_memory_jsonl(target_project, "app", &text, false)
        .await
        .expect("import");
    let imported_old = target.get_memory(old).await.expect("old");
    assert_eq!(imported_old.superseded_by, Some(new));
}
