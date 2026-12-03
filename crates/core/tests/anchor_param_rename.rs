mod support;

use saispace_core::anchor::AnchorKind;
use support::{Repo, anchor, db, index, memory, status};

#[tokio::test]
async fn anchor_param_rename_is_stale() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "fn baz(input: i32) -> i32 { input }\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let body_memory = memory(&db, "baz body", "baz returns input.").await;
    let signature_memory = memory(&db, "baz signature", "baz takes i32.").await;
    anchor(
        &db,
        &repo,
        body_memory,
        "src/lib.rs",
        "baz",
        AnchorKind::Body,
    )
    .await;
    anchor(
        &db,
        &repo,
        signature_memory,
        "src/lib.rs",
        "baz",
        AnchorKind::Signature,
    )
    .await;
    let before = status(&db, body_memory).await[0].observed_hash.clone();

    repo.write("src/lib.rs", "fn baz(value: i32) -> i32 { value }\n");
    repo.commit("rename parameter");
    index(&db, &repo, false).await;

    let body = status(&db, body_memory).await;
    let signature = status(&db, signature_memory).await;
    assert_ne!(body[0].observed_hash, before);
    assert_eq!(body[0].verdict, "stale");
    assert_eq!(body[0].reason.as_deref(), Some("body_changed"));
    assert_eq!(signature[0].verdict, "stale");
    assert_eq!(signature[0].reason.as_deref(), Some("signature_changed"));
    // A parameter rename is semantic under this policy: the body identifier
    // is a token, not whitespace.
}
