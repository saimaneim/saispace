mod support;

use saispace_core::anchor::AnchorKind;
use support::{Repo, anchor, db, index, memory, status};

#[tokio::test]
async fn anchor_move_between_files_is_orphaned() {
    let repo = Repo::new();
    repo.write("src/a.rs", "pub fn moved() -> u8 { 1 }\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let memory_id = memory(&db, "moved", "The moved function returns one.").await;
    anchor(&db, &repo, memory_id, "src/a.rs", "moved", AnchorKind::Body).await;

    repo.remove("src/a.rs");
    repo.write("src/b.rs", "pub fn moved() -> u8 { 1 }\n");
    repo.commit("move");
    index(&db, &repo, false).await;

    let rows = status(&db, memory_id).await;
    assert_eq!(rows[0].verdict, "orphaned");
    assert_eq!(rows[0].reason.as_deref(), Some("symbol_removed"));

    let old: (Option<String>, String) =
        sqlx::query_as("SELECT removed_at, body_hash FROM symbols WHERE file_path = 'src/a.rs'")
            .fetch_one(db.pool())
            .await
            .expect("old symbol");
    let new: (Option<String>, String) =
        sqlx::query_as("SELECT removed_at, body_hash FROM symbols WHERE file_path = 'src/b.rs'")
            .fetch_one(db.pool())
            .await
            .expect("new symbol");
    assert!(old.0.is_some(), "old symbol must stay with removed_at");
    assert_eq!(old.1, new.1, "same function keeps the same body hash");
    assert_eq!(new.0, None);
}
