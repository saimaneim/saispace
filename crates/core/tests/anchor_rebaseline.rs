mod support;

use saispace_core::anchor::AnchorKind;
use support::{Repo, anchor, db, index, memory, status};

async fn stored_hash(db: &saispace_core::Db, memory: uuid::Uuid) -> String {
    sqlx::query_scalar("SELECT anchor_hash FROM symbol_anchors WHERE memory_id = ?1")
        .bind(memory)
        .fetch_one(db.pool())
        .await
        .expect("anchor hash")
}

#[tokio::test]
async fn a_parser_bump_rebaselines_an_unchanged_source() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "fn f() -> i32 { 1 }\n");
    repo.commit("first");
    let db = db().await;
    index(&db, &repo, true).await;
    let memory = memory(&db, "f", "f returns one.").await;
    anchor(&db, &repo, memory, "src/lib.rs", "f", AnchorKind::Body).await;

    // The old anchor was hashed by a previous parser, and the first index with
    // the new one changed the hash without touching the file.
    sqlx::query("UPDATE symbol_anchors SET parser_version = 'tokens-old' WHERE memory_id = ?1")
        .bind(memory)
        .execute(db.pool())
        .await
        .expect("downgrade parser");
    sqlx::query("UPDATE symbols SET body_hash = 'new-body' WHERE qualified_name = 'f'")
        .execute(db.pool())
        .await
        .expect("new parser hash");

    let report = db.refresh_symbol_anchors().await.expect("refresh");
    assert_eq!(report.checked, 1);
    assert_eq!(stored_hash(&db, memory).await, "new-body");
    assert_eq!(status(&db, memory).await[0].verdict, "fresh");
}

#[tokio::test]
async fn a_parser_bump_does_not_accept_a_source_edit() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "fn f() -> i32 { 1 }\n");
    repo.commit("first");
    let db = db().await;
    index(&db, &repo, true).await;
    let memory = memory(&db, "f", "f returns one.").await;
    anchor(&db, &repo, memory, "src/lib.rs", "f", AnchorKind::Body).await;
    let before = stored_hash(&db, memory).await;

    // The source changes while the parser is upgraded: same index run, new
    // blob. The parser bump must not turn the edit into a fresh baseline.
    repo.write("src/lib.rs", "fn f() -> i32 { 2 }\n");
    repo.commit("edit");
    index(&db, &repo, false).await;
    sqlx::query("UPDATE symbol_anchors SET parser_version = 'tokens-old' WHERE memory_id = ?1")
        .bind(memory)
        .execute(db.pool())
        .await
        .expect("downgrade parser");

    let report = db.refresh_symbol_anchors().await.expect("refresh");
    assert_eq!(report.checked, 1);
    assert_eq!(stored_hash(&db, memory).await, before);
    assert_eq!(status(&db, memory).await[0].verdict, "stale");
}
