mod support;

use saispace_core::anchor::AnchorKind;
use support::{Repo, anchor, db, index, memory, status};

#[tokio::test]
async fn anchor_comment_change_is_fresh() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "fn foo() { let x = 1; x + 1 }\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let memory_id = memory(&db, "foo", "The foo function adds one.").await;
    anchor(&db, &repo, memory_id, "src/lib.rs", "foo", AnchorKind::Body).await;
    let before = status(&db, memory_id).await;
    assert_eq!(before[0].verdict, "fresh");

    repo.write(
        "src/lib.rs",
        "fn foo() {\n    // this comment is not a token\n    let x = 1; x + 1\n}\n",
    );
    repo.commit("comment");
    index(&db, &repo, false).await;

    let after = status(&db, memory_id).await;
    assert_eq!(after[0].observed_hash, before[0].observed_hash);
    assert_eq!(after[0].verdict, "fresh");
    assert_eq!(after[0].reason, None);

    let report = db.refresh_symbol_anchors().await.expect("refresh");
    assert_eq!(report.rows[0].verdict, "fresh");
}
