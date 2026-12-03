mod support;

use saispace_core::anchor::AnchorKind;
use support::{Repo, anchor, db, index, memory, status};

#[tokio::test]
async fn anchor_new_symbol_keeps_others_fresh() {
    let repo = Repo::new();
    repo.write(
        "src/lib.rs",
        "fn existing_one() -> i32 { 1 }\nfn existing_two() -> i32 { 2 }\n",
    );
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let one = memory(&db, "one", "existing_one returns one.").await;
    let two = memory(&db, "two", "existing_two returns two.").await;
    anchor(
        &db,
        &repo,
        one,
        "src/lib.rs",
        "existing_one",
        AnchorKind::Body,
    )
    .await;
    anchor(
        &db,
        &repo,
        two,
        "src/lib.rs",
        "existing_two",
        AnchorKind::Body,
    )
    .await;
    let one_before = status(&db, one).await[0].observed_hash.clone();
    let two_before = status(&db, two).await[0].observed_hash.clone();

    repo.write(
        "src/lib.rs",
        "fn existing_one() -> i32 { 1 }\nfn existing_two() -> i32 { 2 }\nfn brand_new() -> i32 { 3 }\n",
    );
    repo.commit("add");
    index(&db, &repo, false).await;

    assert_eq!(status(&db, one).await[0].observed_hash, one_before);
    assert_eq!(status(&db, two).await[0].observed_hash, two_before);
    assert_eq!(status(&db, one).await[0].verdict, "fresh");
    assert_eq!(status(&db, two).await[0].verdict, "fresh");
    let new_removed: Option<String> =
        sqlx::query_scalar("SELECT removed_at FROM symbols WHERE qualified_name = 'brand_new'")
            .fetch_one(db.pool())
            .await
            .expect("new symbol");
    assert_eq!(new_removed, None);
}
