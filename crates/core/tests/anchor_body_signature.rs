mod support;

use saispace_core::MemoryScope;
use saispace_core::anchor::{
    AnchorKind, AnchorSnapshot, Policy, StaleReason, StalenessVerdict, SymbolSnapshot,
    evaluate_staleness,
};
use support::{Repo, anchor, db, index, memory, status};

#[tokio::test]
async fn anchor_body_vs_signature_policy() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "fn qux(a: i32) -> i32 { a + 1 }\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let body_memory = memory(&db, "qux body", "qux adds one.").await;
    let signature_memory = memory(&db, "qux signature", "qux takes i32.").await;
    anchor(
        &db,
        &repo,
        body_memory,
        "src/lib.rs",
        "qux",
        AnchorKind::Body,
    )
    .await;
    anchor(
        &db,
        &repo,
        signature_memory,
        "src/lib.rs",
        "qux",
        AnchorKind::Signature,
    )
    .await;
    let signature_before = status(&db, signature_memory).await[0].observed_hash.clone();

    repo.write("src/lib.rs", "fn qux(a: i32) -> i32 { a + 2 }\n");
    repo.commit("body");
    index(&db, &repo, false).await;

    let body = status(&db, body_memory).await;
    let signature = status(&db, signature_memory).await;
    assert_eq!(body[0].verdict, "stale");
    assert_eq!(body[0].reason.as_deref(), Some("body_changed"));
    assert_eq!(signature[0].observed_hash, signature_before);
    assert_eq!(signature[0].verdict, "fresh");

    let hits = db
        .search_scoped("qux", MemoryScope::All, Some(5))
        .await
        .expect("search");
    assert!(
        hits.iter()
            .any(|hit| hit.title == "qux body" && hit.anchor.as_deref() == Some("stale")),
        "{hits:?}"
    );

    db.reanchor_memory(body_memory).await.expect("reanchor");
    assert_eq!(status(&db, body_memory).await[0].verdict, "fresh");

    repo.write("src/lib.rs", "fn other() {}\n");
    repo.commit("remove");
    index(&db, &repo, false).await;
    assert!(db.reanchor_memory(body_memory).await.is_err());
    assert_eq!(status(&db, body_memory).await[0].verdict, "orphaned");

    let file_verdict = evaluate_staleness(
        &AnchorSnapshot {
            kind: AnchorKind::File,
            hash: "old-file".to_string(),
        },
        Some(&SymbolSnapshot {
            body_hash: "old-file".to_string(),
            signature_hash: String::new(),
            content_hash: "new-file".to_string(),
            file_exists: true,
            removed: false,
        }),
        &Policy {
            anchor_kind: AnchorKind::File,
        },
    );
    assert_eq!(
        file_verdict,
        StalenessVerdict::Stale(StaleReason::FileChanged)
    );
}
