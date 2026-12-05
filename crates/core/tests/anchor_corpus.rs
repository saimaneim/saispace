//! A synthetic 20-commit corpus: 10 non-semantic changes and 10 body changes.
//! The first ten must have zero false positives.

mod support;

use saispace_core::anchor::AnchorKind;
use support::{Repo, anchor, db, index, memory, status};

#[tokio::test]
async fn anchor_corpus_has_zero_false_positives() {
    let repo = Repo::new();
    let mut memories = Vec::new();
    for i in 0..10 {
        repo.write(
            &format!("src/f{i}.rs"),
            &format!("fn target_{i}() -> i32 {{ {i} }}\n"),
        );
    }
    repo.commit("initial");

    let db = db().await;
    index(&db, &repo, true).await;
    for i in 0..10 {
        let memory_id = memory(&db, &format!("f{i}"), &format!("target_{i} returns {i}")).await;
        anchor(
            &db,
            &repo,
            memory_id,
            &format!("src/f{i}.rs"),
            &format!("target_{i}"),
            AnchorKind::Body,
        )
        .await;
        memories.push(memory_id);
    }

    let mut table = Vec::new();
    for (i, memory_id) in memories.iter().enumerate() {
        repo.write(
            &format!("src/f{i}.rs"),
            &format!("fn target_{i}() -> i32 {{\n    // non-semantic\n    {i}\n}}\n"),
        );
        repo.commit(&format!("comment {i}"));
        index(&db, &repo, false).await;
        let verdict = status(&db, *memory_id).await[0].verdict.clone();
        table.push(format!("comment-{i} expected=fresh got={verdict}"));
        assert_eq!(verdict, "fresh", "comment {i} is a false positive");
    }
    for (i, memory_id) in memories.iter().enumerate() {
        repo.write(
            &format!("src/f{i}.rs"),
            &format!(
                "fn target_{i}() -> i32 {{\n    // non-semantic\n    {}\n}}\n",
                100 + i
            ),
        );
        repo.commit(&format!("body {i}"));
        index(&db, &repo, false).await;
        let row = status(&db, *memory_id).await;
        let verdict = row[0].verdict.clone();
        table.push(format!("body-{i} expected=stale got={verdict}"));
        assert_eq!(verdict, "stale", "body {i} must be stale");
        assert_eq!(
            row[0].reason.as_deref(),
            Some("body_changed"),
            "body {i} must be a detected literal change, not an unverifiable file"
        );
    }
    println!("{}", table.join("\n"));
}
