mod support;

use saispace_core::MemoryScope;
use saispace_core::anchor::AnchorKind;
use support::{Repo, anchor, db, index, memory, status};

fn repo_root(repo: &Repo) -> String {
    repo.path()
        .canonicalize()
        .expect("canonical")
        .to_string_lossy()
        .to_string()
}

#[tokio::test]
async fn anchor_delete_is_orphaned() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "fn deleted() {}\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let memory_id = memory(&db, "deleted", "The deleted function did nothing.").await;
    anchor(
        &db,
        &repo,
        memory_id,
        "src/lib.rs",
        "deleted",
        AnchorKind::Body,
    )
    .await;

    repo.write("src/lib.rs", "fn kept() {}\n");
    repo.commit("delete");
    index(&db, &repo, false).await;

    let rows = status(&db, memory_id).await;
    assert_eq!(rows[0].verdict, "orphaned");
    assert_eq!(rows[0].reason.as_deref(), Some("symbol_removed"));
    let removed: Option<String> =
        sqlx::query_scalar("SELECT removed_at FROM symbols WHERE qualified_name = 'deleted'")
            .fetch_one(db.pool())
            .await
            .expect("symbol");
    assert!(removed.is_some());

    let hits = db
        .search_scoped("deleted", MemoryScope::All, Some(5))
        .await
        .expect("search");
    assert!(hits.iter().any(|hit| hit.title == "deleted"));
}

#[tokio::test]
async fn full_index_retires_deleted_files_and_sets_metadata() {
    let repo = Repo::new();
    repo.write("src/a.rs", "pub fn kept() {}\n");
    repo.write("src/b.rs", "pub fn gone() {}\n");
    repo.commit("first");
    let db = db().await;
    index(&db, &repo, true).await;
    let memory_id = memory(&db, "gone", "The gone function is anchored.").await;
    anchor(&db, &repo, memory_id, "src/b.rs", "gone", AnchorKind::Body).await;

    repo.remove("src/b.rs");
    repo.commit("delete file");
    index(&db, &repo, true).await;

    let rows = status(&db, memory_id).await;
    assert_eq!(rows[0].verdict, "orphaned");
    let removed: Option<String> =
        sqlx::query_scalar("SELECT removed_at FROM symbols WHERE file_path = 'src/b.rs'")
            .fetch_one(db.pool())
            .await
            .expect("symbol");
    assert!(removed.is_some());
    assert!(
        db.symbol_parse_meta(&repo_root(&repo), "src/b.rs")
            .await
            .expect("meta")
            .is_none()
    );
}
