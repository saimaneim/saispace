mod support;

use saispace_core::anchor::AnchorKind;
use saispace_core::models::AnchorState;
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

#[tokio::test]
async fn reanchor_refreshes_symbols_in_a_plain_workspace() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("lib.rs"), "fn run() -> i32 { 1 }\n").expect("write");
    let db = db().await;
    saispace_core::anchor::index_repo(&db, dir.path(), true)
        .await
        .expect("index");
    let repo_root = saispace_core::db::memory_anchors::root_key(dir.path());
    let id = memory(&db, "run", "run returns one.").await;
    let symbol = db
        .symbol_id(&repo_root, "lib.rs", "run")
        .await
        .expect("symbol query")
        .expect("symbol");
    db.add_symbol_anchor(id, symbol, AnchorKind::Body)
        .await
        .expect("anchor");

    std::fs::write(dir.path().join("lib.rs"), "fn run() -> i32 { 2 }\n").expect("edit");
    saispace_core::anchor::index_repo(&db, dir.path(), false)
        .await
        .expect("reindex");

    let (_files, symbols) = db
        .reanchor_memory_counts(id)
        .await
        .expect("a plain workspace can be refreshed");
    assert_eq!(symbols, 1, "the plain-workspace symbol is refreshed");
}

#[tokio::test]
async fn a_removed_symbol_leaves_the_file_anchor_in_charge() {
    let repo = Repo::new();
    repo.write(
        "src/lib.rs",
        "fn kept() -> i32 { 1 }\nfn removed() -> i32 { 2 }\n",
    );
    repo.commit("first");
    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "removed", "removed returns two.").await;
    db.anchor_memory(id, repo.path(), &["src/lib.rs".to_string()])
        .await
        .expect("file anchor");
    anchor(&db, &repo, id, "src/lib.rs", "removed", AnchorKind::Body).await;

    repo.write("src/lib.rs", "fn kept() -> i32 { 1 }\n");
    repo.commit("remove the symbol");
    index(&db, &repo, false).await;

    let states = db.anchor_states(&[id]).await.expect("states");
    assert_eq!(
        states.get(&id),
        Some(&AnchorState::Stale),
        "a confirmed removal leaves the file row, not Orphaned, in charge"
    );
}
