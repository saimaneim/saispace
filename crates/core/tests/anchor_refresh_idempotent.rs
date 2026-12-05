mod support;

use saispace_core::anchor::AnchorKind;
use support::{Repo, anchor, db, index, memory, status};

async fn snapshot(
    db: &saispace_core::Db,
) -> (
    Vec<(String, String, Option<String>)>,
    Vec<(i64, String, String)>,
    String,
) {
    let symbols: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT qualified_name, body_hash, removed_at FROM symbols ORDER BY qualified_name",
    )
    .fetch_all(db.pool())
    .await
    .expect("symbols");
    let anchors: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT a.id, a.anchor_hash, a.staleness_state FROM symbol_anchors a ORDER BY a.id",
    )
    .fetch_all(db.pool())
    .await
    .expect("anchors");
    let parsed_at: String = sqlx::query_scalar(
        "SELECT parsed_at FROM symbol_parse_meta WHERE file_path = 'src/lib.rs'",
    )
    .fetch_one(db.pool())
    .await
    .expect("parsed_at");
    (symbols, anchors, parsed_at)
}

#[tokio::test]
async fn anchor_refresh_is_idempotent() {
    let repo = Repo::new();
    repo.write(
        "src/lib.rs",
        "fn fresh() -> i32 { 1 }\nfn stale() -> i32 { 2 }\nfn orphan() -> i32 { 3 }\n",
    );
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let fresh = memory(&db, "fresh", "fresh returns one.").await;
    let stale = memory(&db, "stale", "stale returns two.").await;
    let orphan = memory(&db, "orphan", "orphan returns three.").await;
    anchor(&db, &repo, fresh, "src/lib.rs", "fresh", AnchorKind::Body).await;
    anchor(&db, &repo, stale, "src/lib.rs", "stale", AnchorKind::Body).await;
    anchor(&db, &repo, orphan, "src/lib.rs", "orphan", AnchorKind::Body).await;

    repo.write(
        "src/lib.rs",
        "fn fresh() -> i32 { 1 }\nfn stale() -> i32 { 20 }\n",
    );
    repo.commit("change and remove");
    index(&db, &repo, false).await;

    let first = db.refresh_symbol_anchors().await.expect("first refresh");
    let first_snapshot = snapshot(&db).await;
    let mut first_status = Vec::new();
    for id in [fresh, stale, orphan] {
        first_status.push(status(&db, id).await);
    }
    assert_eq!(first.checked, 3);

    // The CLI refresh indexes first; an unchanged repository must skip the
    // file and leave parsed_at alone.
    index(&db, &repo, false).await;
    let after_skip = snapshot(&db).await;
    assert_eq!(first_snapshot.2, after_skip.2);
    let second = db.refresh_symbol_anchors().await.expect("second refresh");
    let second_snapshot = snapshot(&db).await;
    let mut second_status = Vec::new();
    for id in [fresh, stale, orphan] {
        second_status.push(status(&db, id).await);
    }
    assert_eq!(first.checked, second.checked);
    assert_eq!(first_snapshot, second_snapshot);
    assert_eq!(first_status, second_status);
}
