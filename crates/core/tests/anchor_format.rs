mod support;

use saispace_core::anchor::AnchorKind;
use support::{Repo, anchor, db, index, memory, status};

#[tokio::test]
async fn anchor_reformat_is_fresh() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "fn bar() {\n    let y = 2;\n    y * 2\n}\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let body_memory = memory(&db, "bar body", "bar doubles y.").await;
    let signature_memory = memory(&db, "bar signature", "bar takes nothing.").await;
    anchor(
        &db,
        &repo,
        body_memory,
        "src/lib.rs",
        "bar",
        AnchorKind::Body,
    )
    .await;
    anchor(
        &db,
        &repo,
        signature_memory,
        "src/lib.rs",
        "bar",
        AnchorKind::Signature,
    )
    .await;
    let body_before = status(&db, body_memory).await[0].observed_hash.clone();
    let signature_before = status(&db, signature_memory).await[0].observed_hash.clone();

    repo.write(
        "src/lib.rs",
        "fn bar() {\n\tlet y = 2;\n\n\ty *\n\t\t2\n}\n",
    );
    repo.commit("format");
    index(&db, &repo, false).await;

    let body_after = status(&db, body_memory).await;
    let signature_after = status(&db, signature_memory).await;
    assert_eq!(body_after[0].observed_hash, body_before);
    assert_eq!(signature_after[0].observed_hash, signature_before);
    assert_eq!(body_after[0].verdict, "fresh");
    assert_eq!(signature_after[0].verdict, "fresh");
}
