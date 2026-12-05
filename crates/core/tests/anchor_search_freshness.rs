//! Search must not call an anchor fresh from an outdated symbol index.

mod support;

use saispace_core::MemoryScope;
use saispace_core::anchor::AnchorKind;
use saispace_core::models::AnchorState;
use support::{Repo, anchor, db, index, memory, status};

fn head(repo: &Repo) -> String {
    let mut command = std::process::Command::new("git");
    command
        .arg("-C")
        .arg(repo.path())
        .args(["rev-parse", "HEAD"]);
    for var in saispace_core::git_history::REPO_ENV_VARS {
        command.env_remove(var);
    }
    let out = command.output().expect("git");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[tokio::test]
async fn an_edit_since_the_index_is_not_fresh() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "pub fn needle() -> u8 { 1 }\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "needle", "needle starts at one.").await;
    anchor(&db, &repo, id, "src/lib.rs", "needle", AnchorKind::Body).await;
    let states = db.anchor_states(&[id]).await.expect("states");
    assert_eq!(states.get(&id), Some(&AnchorState::Fresh));

    // Same symbol according to the index, different bytes on disk.
    repo.write("src/lib.rs", "pub fn needle() -> u8 { 2 }\n");

    let states = db.anchor_states(&[id]).await.expect("states");
    assert_eq!(states.get(&id), Some(&AnchorState::Stale));

    let hits = db
        .search_scoped("needle", MemoryScope::All, Some(5))
        .await
        .expect("search");
    let hit = hits.iter().find(|hit| hit.id == id).expect("hit");
    assert_eq!(hit.anchor.as_deref(), Some("stale"));
}

#[tokio::test]
async fn a_fresh_symbol_does_not_hide_a_stale_file_anchor() {
    let repo = Repo::new();
    repo.write("src/a.rs", "pub fn a() -> u8 { 1 }\n");
    repo.write("src/b.rs", "pub fn b() -> u8 { 1 }\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "pair", "a and b work together.").await;
    db.set_memory_anchors(id, repo.path(), &["src/a.rs".to_string()], &head(&repo))
        .await
        .expect("file anchor");
    anchor(&db, &repo, id, "src/b.rs", "b", AnchorKind::Body).await;

    repo.write("src/a.rs", "pub fn a() -> u8 { 2 }\n");
    assert_eq!(status(&db, id).await[0].verdict, "fresh");

    let states = db.anchor_states(&[id]).await.expect("states");
    assert_eq!(
        states.get(&id),
        Some(&AnchorState::Stale),
        "the file anchor of a.rs must survive the fresh symbol of b.rs"
    );
}

#[tokio::test]
async fn an_anchor_with_an_unknown_root_is_never_fresh() {
    let db = db().await;
    let id = memory(&db, "legacy", "legacy anchor without a repository.").await;
    sqlx::query(
        "INSERT INTO symbols
         (id, repo_root, file_path, lang, kind, qualified_name, start_byte, end_byte,
          start_line, end_line, content_hash, signature_hash, body_hash, last_seen_commit,
          removed_at)
         VALUES (50, '', 'src/lib.rs', 'rust', 'function', 'legacy', 0, 1, 1, 1,
                 'c', 's', 'body', NULL, NULL)",
    )
    .execute(db.pool())
    .await
    .expect("symbol");
    // Insert directly: there is no checkout to verify against.
    sqlx::query(
        "INSERT INTO symbol_anchors
         (memory_id, symbol_id, anchor_kind, anchor_hash, staleness_state, created_at)
         VALUES (?1, 50, 'body', 'body', 'fresh', 'now')",
    )
    .bind(id)
    .execute(db.pool())
    .await
    .expect("anchor");

    let states = db.anchor_states(&[id]).await.expect("states");
    assert_eq!(states.get(&id), Some(&AnchorState::Stale));
    let rows = support::status(&db, id).await;
    assert_eq!(rows[0].verdict, "stale");
    assert_eq!(rows[0].reason.as_deref(), Some("unknown_repository"));
    assert_eq!(rows[0].observed_hash, "unavailable");
}

#[tokio::test]
async fn an_explicit_file_anchor_still_tracks_the_file() {
    let repo = Repo::new();
    repo.write("src/a.rs", "pub fn a() -> u8 { 1 }\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "a", "a returns one.").await;
    db.add_file_anchor(id, repo.path(), "src/a.rs")
        .await
        .expect("file anchor");
    anchor(&db, &repo, id, "src/a.rs", "a", AnchorKind::Body).await;

    repo.write("src/a.rs", "// Note.\npub fn a() -> u8 { 1 }\n");
    index(&db, &repo, false).await;
    assert_eq!(status(&db, id).await[0].verdict, "fresh");

    let states = db.anchor_states(&[id]).await.expect("states");
    assert_eq!(
        states.get(&id),
        Some(&AnchorState::Stale),
        "an explicit file anchor still follows its file"
    );
}

#[tokio::test]
async fn a_deleted_anchored_file_is_orphaned() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "pub fn needle() -> u8 { 1 }\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "needle", "needle starts at one.").await;
    anchor(&db, &repo, id, "src/lib.rs", "needle", AnchorKind::Body).await;

    repo.remove("src/lib.rs");

    let states = db.anchor_states(&[id]).await.expect("states");
    assert_eq!(states.get(&id), Some(&AnchorState::Orphaned));
    let rows = support::status(&db, id).await;
    assert_eq!(rows[0].verdict, "orphaned");
    assert_eq!(rows[0].reason.as_deref(), Some("file_removed"));
}

#[cfg(unix)]
#[tokio::test]
async fn an_unreadable_anchored_file_is_not_reported_as_removed() {
    use std::os::unix::fs::PermissionsExt;

    let repo = Repo::new();
    repo.write("src/lib.rs", "pub fn needle() -> u8 { 1 }\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "needle", "needle starts at one.").await;
    anchor(&db, &repo, id, "src/lib.rs", "needle", AnchorKind::Body).await;

    let path = repo.path().join("src/lib.rs");
    let original = std::fs::metadata(&path).expect("metadata").permissions();
    let mut locked = original.clone();
    locked.set_mode(0o000);
    std::fs::set_permissions(&path, locked).expect("chmod");
    if std::fs::read(&path).is_ok() {
        // A privileged test process ignores the mode; there is nothing to test.
        std::fs::set_permissions(&path, original).expect("restore");
        return;
    }
    let rows = support::status(&db, id).await;
    std::fs::set_permissions(&path, original).expect("restore");

    assert_eq!(rows[0].verdict, "stale", "unreadable is unverifiable");
    assert_eq!(rows[0].reason.as_deref(), Some("file_changed"));
}

#[tokio::test]
async fn a_comment_edit_since_the_index_keeps_a_symbol_fresh() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "pub fn needle() -> u8 { 1 }\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "needle", "needle starts at one.").await;
    anchor(&db, &repo, id, "src/lib.rs", "needle", AnchorKind::Body).await;

    repo.write("src/lib.rs", "// Note.\npub fn needle() -> u8 { 1 }\n");

    let states = db.anchor_states(&[id]).await.expect("states");
    assert_eq!(states.get(&id), Some(&AnchorState::Fresh));

    repo.write("src/lib.rs", "// Note.\npub fn needle() -> u8 { 2 }\n");
    let states = db.anchor_states(&[id]).await.expect("states");
    assert_eq!(states.get(&id), Some(&AnchorState::Stale));
}

#[tokio::test]
async fn status_reports_an_edit_that_was_not_indexed() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "pub fn needle() -> u8 { 1 }\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "needle", "needle starts at one.").await;
    anchor(&db, &repo, id, "src/lib.rs", "needle", AnchorKind::Body).await;
    assert_eq!(support::status(&db, id).await[0].verdict, "fresh");

    repo.write("src/lib.rs", "pub fn needle() -> u8 { 2 }\n");

    let rows = support::status(&db, id).await;
    assert_eq!(rows[0].verdict, "stale");
    assert_eq!(rows[0].reason.as_deref(), Some("body_changed"));

    repo.write("src/lib.rs", "// Note.\npub fn needle() -> u8 { 2 }\n");
    let rows = support::status(&db, id).await;
    assert_eq!(rows[0].verdict, "stale", "the body still differs");
    assert_eq!(rows[0].reason.as_deref(), Some("body_changed"));
}

#[tokio::test]
async fn a_cosmetic_edit_that_was_not_indexed_is_not_a_symbol_change() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "pub fn needle() -> u8 { 1 }\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "needle", "needle starts at one.").await;
    anchor(&db, &repo, id, "src/lib.rs", "needle", AnchorKind::Body).await;

    repo.write(
        "src/lib.rs",
        "// A note.\npub fn needle() -> u8 {\n    1\n}\n",
    );

    let rows = support::status(&db, id).await;
    assert_eq!(rows[0].verdict, "fresh", "{rows:?}");
}

#[tokio::test]
async fn a_restored_file_clears_a_tombstone_verdict() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "pub fn needle() -> u8 { 1 }\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "needle", "needle starts at one.").await;
    anchor(&db, &repo, id, "src/lib.rs", "needle", AnchorKind::Body).await;

    let source = repo.path().join("src/lib.rs");
    let saved = std::fs::read(&source).expect("read");
    std::fs::remove_file(&source).expect("remove");
    index(&db, &repo, false).await;
    let removed: Option<String> = sqlx::query_scalar(
        "SELECT removed_at FROM symbols
         WHERE file_path = 'src/lib.rs' AND qualified_name = 'needle'",
    )
    .fetch_one(db.pool())
    .await
    .expect("tombstone");
    assert!(removed.is_some(), "the index must persist the tombstone");
    assert_eq!(
        db.anchor_states(&[id]).await.expect("states").get(&id),
        Some(&AnchorState::Orphaned)
    );

    std::fs::write(&source, saved).expect("restore");
    assert_eq!(
        db.anchor_states(&[id]).await.expect("states").get(&id),
        Some(&AnchorState::Fresh),
        "the restored file holds the anchored symbol again"
    );
}

#[tokio::test]
async fn a_syntax_broken_file_is_not_orphaned() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "pub fn needle() -> u8 { 1 }\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "needle", "needle starts at one.").await;
    anchor(&db, &repo, id, "src/lib.rs", "needle", AnchorKind::Body).await;

    repo.write("src/lib.rs", "fn {{ broken\n");

    let rows = support::status(&db, id).await;
    assert_eq!(rows[0].verdict, "stale", "a partial parse proves nothing");
}

#[tokio::test]
async fn duplicate_definitions_keep_the_last_one_fresh() {
    let repo = Repo::new();
    repo.write(
        "src/a.py",
        "def f():\n    return 1\n\ndef f():\n    return 2\n",
    );
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "f", "f returns two.").await;
    anchor(&db, &repo, id, "src/a.py", "f", AnchorKind::Body).await;

    // The last definition owns the key: changing only the first body stays
    // fresh, while changing the last body must be a detected edit.
    repo.write(
        "src/a.py",
        "def f():\n    return 9\n\ndef f():\n    return 2\n",
    );
    assert_eq!(status(&db, id).await[0].verdict, "fresh");

    repo.write(
        "src/a.py",
        "def f():\n    return 1\n\ndef f():\n    return 9\n",
    );
    let rows = status(&db, id).await;
    assert_eq!(rows[0].verdict, "stale");
    assert_eq!(rows[0].reason.as_deref(), Some("body_changed"));
    let states = db.anchor_states(&[id]).await.expect("states");
    assert_eq!(states.get(&id), Some(&AnchorState::Stale));
}
