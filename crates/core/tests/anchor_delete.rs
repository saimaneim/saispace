mod support;

use saispace_core::MemoryScope;
use saispace_core::anchor::AnchorKind;
use support::{Repo, anchor, db, index, memory, status};

#[tokio::test]
async fn anchor_delete_is_orphaned() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "fn deleted() {}\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let memory_id = memory(&db, "deleted", "The deleted function did nothing.").await;
    anchor(&db, memory_id, "src/lib.rs", "deleted", AnchorKind::Body).await;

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
