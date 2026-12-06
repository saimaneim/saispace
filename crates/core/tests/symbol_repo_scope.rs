mod support;

use saispace_core::anchor::AnchorKind;
use support::{Repo, anchor, db, index, memory, status};

fn root(repo: &Repo) -> String {
    saispace_core::db::memory_anchors::root_key(repo.path())
}

#[tokio::test]
async fn two_repos_with_the_same_path_and_symbol_stay_separate() {
    let one = Repo::new();
    one.write("src/lib.rs", "pub fn shared() -> u8 { 1 }\n");
    one.commit("first");
    let two = Repo::new();
    two.write("src/lib.rs", "pub fn shared() -> u8 { 2 }\n");
    two.commit("first");

    let db = db().await;
    index(&db, &one, true).await;
    index(&db, &two, true).await;

    let roots: Vec<String> = sqlx::query_scalar(
        "SELECT repo_root FROM symbols WHERE file_path = 'src/lib.rs' ORDER BY repo_root",
    )
    .fetch_all(db.pool())
    .await
    .expect("roots");
    assert_eq!(roots.len(), 2, "each repository keeps its own symbol");
    assert_ne!(roots[0], roots[1]);
    assert_eq!(
        db.last_symbol_commit(&root(&one)).await.expect("one"),
        Some(one.head())
    );
    assert_eq!(
        db.last_symbol_commit(&root(&two)).await.expect("two"),
        Some(two.head())
    );

    let first = memory(&db, "first", "shared starts one.").await;
    anchor(&db, &one, first, "src/lib.rs", "shared", AnchorKind::Body).await;
    let second = memory(&db, "second", "shared starts two.").await;
    anchor(&db, &two, second, "src/lib.rs", "shared", AnchorKind::Body).await;

    assert_eq!(status(&db, first).await[0].repo_root, root(&one));
    assert_eq!(status(&db, second).await[0].repo_root, root(&two));

    // Changing one checkout leaves the other verdict alone.
    one.write("src/lib.rs", "pub fn shared() -> u8 { 10 }\n");
    one.commit("change one");
    index(&db, &one, false).await;
    assert_eq!(status(&db, first).await[0].verdict, "stale");
    assert_eq!(status(&db, second).await[0].verdict, "fresh");
}

#[tokio::test]
async fn retiring_a_file_only_touches_its_repository() {
    let one = Repo::new();
    one.write("src/lib.rs", "pub fn shared() -> u8 { 1 }\n");
    one.commit("first");
    let two = Repo::new();
    two.write("src/lib.rs", "pub fn shared() -> u8 { 2 }\n");
    two.commit("first");

    let db = db().await;
    index(&db, &one, true).await;
    index(&db, &two, true).await;

    one.remove("src/lib.rs");
    one.commit("remove");
    index(&db, &one, true).await;

    let live: Vec<String> = sqlx::query_scalar(
        "SELECT repo_root FROM symbols
         WHERE file_path = 'src/lib.rs' AND removed_at IS NULL",
    )
    .fetch_all(db.pool())
    .await
    .expect("live");
    assert_eq!(live, vec![root(&two)], "only the retired repo lost symbols");
}

trait Head {
    fn head(&self) -> String;
}

impl Head for Repo {
    fn head(&self) -> String {
        let mut command = std::process::Command::new("git");
        command
            .arg("-C")
            .arg(self.path())
            .args(["rev-parse", "HEAD"]);
        for var in saispace_core::git_history::REPO_ENV_VARS {
            command.env_remove(var);
        }
        let out = command.output().expect("git");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }
}

#[tokio::test]
async fn reanchor_leaves_an_unavailable_repository_alone() {
    let one = Repo::new();
    one.write("src/lib.rs", "pub fn shared() -> u8 { 1 }\n");
    one.commit("first");
    let two = Repo::new();
    two.write("src/lib.rs", "pub fn shared() -> u8 { 2 }\n");
    two.commit("first");

    let db = db().await;
    index(&db, &one, true).await;
    index(&db, &two, true).await;
    let id = memory(&db, "pair", "shared in two checkouts.").await;
    let first = anchor(&db, &one, id, "src/lib.rs", "shared", AnchorKind::Body).await;
    let second = anchor(&db, &two, id, "src/lib.rs", "shared", AnchorKind::Body).await;
    let first_hash: String =
        sqlx::query_scalar("SELECT anchor_hash FROM symbol_anchors WHERE symbol_id = ?1")
            .bind(first)
            .fetch_one(db.pool())
            .await
            .expect("first hash");
    for symbol in [first, second] {
        sqlx::query("UPDATE symbol_anchors SET anchor_hash = 'sentinel' WHERE symbol_id = ?1")
            .bind(symbol)
            .execute(db.pool())
            .await
            .expect("sentinel");
    }

    std::fs::remove_dir_all(two.path()).expect("remove checkout");
    db.reanchor_memory(id).await.expect("reanchor");

    let hash = |symbol: i64| {
        let db = &db;
        async move {
            sqlx::query_scalar::<_, String>(
                "SELECT anchor_hash FROM symbol_anchors WHERE symbol_id = ?1",
            )
            .bind(symbol)
            .fetch_one(db.pool())
            .await
            .expect("hash")
        }
    };
    assert_eq!(
        hash(first).await,
        first_hash,
        "the available repo is refreshed from its own index"
    );
    assert_eq!(
        hash(second).await,
        "sentinel",
        "an unavailable repository keeps its snapshot"
    );
}

#[tokio::test]
async fn reanchor_errors_when_no_anchored_repository_is_reachable() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "pub fn shared() -> u8 { 1 }\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "gone", "shared in a deleted checkout.").await;
    anchor(&db, &repo, id, "src/lib.rs", "shared", AnchorKind::Body).await;

    std::fs::remove_dir_all(repo.path()).expect("remove checkout");
    assert!(
        db.reanchor_memory(id).await.is_err(),
        "a refresh that reached no repository must not report success"
    );
}

#[tokio::test]
async fn a_directory_cannot_be_recorded_as_a_file_anchor() {
    let repo = Repo::new();
    repo.write("src/a.rs", "pub fn a() -> u8 { 1 }\n");
    repo.commit("first");

    let db = db().await;
    let id = memory(&db, "tree", "src is a folder.").await;
    assert!(
        db.add_file_anchor(id, repo.path(), "src").await.is_err(),
        "a directory has no blob to anchor"
    );
    let anchors: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM memory_anchors")
        .fetch_one(db.pool())
        .await
        .expect("count");
    assert_eq!(anchors, 0);
}

#[tokio::test]
async fn an_untracked_file_anchor_compares_the_recorded_blob() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "pub fn a() -> u8 { 1 }\n");
    repo.commit("first");

    let db = db().await;
    let id = memory(&db, "notes", "notes.txt has the plan").await;
    repo.write("notes.txt", "one\n");
    db.add_file_anchor(id, repo.path(), "notes.txt")
        .await
        .expect("anchor");
    assert_eq!(
        db.anchor_states(&[id]).await.expect("states").get(&id),
        Some(&saispace_core::models::AnchorState::Fresh)
    );
    repo.write("notes.txt", "two\n");
    assert_eq!(
        db.anchor_states(&[id]).await.expect("states").get(&id),
        Some(&saispace_core::models::AnchorState::Stale)
    );
    db.reanchor_memory(id).await.expect("reanchor");
    assert_eq!(
        db.anchor_states(&[id]).await.expect("states").get(&id),
        Some(&saispace_core::models::AnchorState::Fresh),
        "reanchor installs a fresh baseline"
    );

    repo.write("notes.txt", "three\n");
    assert_eq!(
        db.anchor_states(&[id]).await.expect("states").get(&id),
        Some(&saispace_core::models::AnchorState::Stale),
        "an untracked edit still changes the blob"
    );
}

#[tokio::test]
async fn replacing_a_symbol_keeps_an_explicit_file_anchor() {
    let repo = Repo::new();
    repo.write("src/a.rs", "pub fn shared() -> u8 { 1 }\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "moved", "shared returns one").await;
    db.add_file_anchor(id, repo.path(), "src/a.rs")
        .await
        .expect("legacy anchor");
    let old = anchor(&db, &repo, id, "src/a.rs", "shared", AnchorKind::Body).await;

    repo.remove("src/a.rs");
    repo.write("src/b.rs", "pub fn shared() -> u8 { 1 }\n");
    repo.commit("move");
    index(&db, &repo, false).await;
    let root = saispace_core::db::memory_anchors::root_key(repo.path());
    let new = db
        .symbol_id(&root, "src/b.rs", "shared")
        .await
        .expect("symbol")
        .expect("indexed");
    db.replace_symbol_anchor(id, old, new, AnchorKind::Body)
        .await
        .expect("replace");
    let bindings: Vec<i64> =
        sqlx::query_scalar("SELECT symbol_id FROM symbol_anchors WHERE memory_id = ?1")
            .bind(id)
            .fetch_all(db.pool())
            .await
            .expect("bindings");
    assert_eq!(bindings, vec![new]);

    let files: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM memory_anchors WHERE memory_id = ?1")
        .bind(id)
        .fetch_one(db.pool())
        .await
        .expect("count");
    assert_eq!(
        files, 1,
        "an explicit file anchor is not the symbol's to drop"
    );

    // The documented recovery: a refresh confirms the old file is gone and
    // removes its anchor.
    db.reanchor_memory(id).await.expect("reanchor");
    let files: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM memory_anchors WHERE memory_id = ?1")
        .bind(id)
        .fetch_one(db.pool())
        .await
        .expect("count");
    assert_eq!(files, 0, "the confirmed-missing file goes on refresh");
}

#[tokio::test]
async fn replacing_onto_the_same_kind_keeps_the_destination_anchor() {
    let repo = Repo::new();
    repo.write(
        "src/a.rs",
        "pub fn first() -> u8 { 1 }\npub fn second() -> u8 { 2 }\n",
    );
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "pair", "first and second").await;
    let first = anchor(&db, &repo, id, "src/a.rs", "first", AnchorKind::Body).await;
    let second = anchor(&db, &repo, id, "src/a.rs", "second", AnchorKind::Body).await;
    let before: (String, String) = sqlx::query_as(
        "SELECT anchor_kind, anchor_hash FROM symbol_anchors WHERE memory_id = ?1 AND symbol_id = ?2",
    )
    .bind(id)
    .bind(second)
    .fetch_one(db.pool())
    .await
    .expect("destination anchor");

    db.replace_symbol_anchor(id, first, second, AnchorKind::Body)
        .await
        .expect("replacing with the same kind");

    let bindings: Vec<i64> =
        sqlx::query_scalar("SELECT symbol_id FROM symbol_anchors WHERE memory_id = ?1")
            .bind(id)
            .fetch_all(db.pool())
            .await
            .expect("bindings");
    assert_eq!(bindings, vec![second]);
    let after: (String, String) = sqlx::query_as(
        "SELECT anchor_kind, anchor_hash FROM symbol_anchors WHERE memory_id = ?1 AND symbol_id = ?2",
    )
    .bind(id)
    .bind(second)
    .fetch_one(db.pool())
    .await
    .expect("destination anchor");
    assert_eq!(before, after, "the destination keeps its baseline");
}

#[tokio::test]
async fn replacing_onto_another_kind_is_rejected() {
    let repo = Repo::new();
    repo.write(
        "src/a.rs",
        "pub fn first() -> u8 { 1 }\npub fn second() -> u8 { 2 }\n",
    );
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "pair", "first and second").await;
    let first = anchor(&db, &repo, id, "src/a.rs", "first", AnchorKind::Body).await;
    let second = anchor(&db, &repo, id, "src/a.rs", "second", AnchorKind::Signature).await;

    let err = db
        .replace_symbol_anchor(id, first, second, AnchorKind::Body)
        .await
        .expect_err("a kind conflict must not replace");
    assert!(format!("{err}").contains("another kind"));
}

#[tokio::test]
async fn reanchor_rejects_a_root_outside_the_guarded_set() {
    let repo = Repo::new();
    repo.write("src/a.rs", "pub fn run() -> u8 { 1 }\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "guarded", "run returns one").await;
    anchor(&db, &repo, id, "src/a.rs", "run", AnchorKind::Body).await;

    let none: Vec<String> = Vec::new();
    let err = db
        .reanchor_memory_counts_in(id, Some(&none))
        .await
        .expect_err("an unguarded root must not be refreshed");
    assert!(format!("{err}").contains("changed while refreshing"));

    let allowed = vec![root(&repo)];
    db.reanchor_memory_counts_in(id, Some(&allowed))
        .await
        .expect("a guarded root refreshes");
}

#[tokio::test]
async fn an_anchor_is_rejected_when_the_index_no_longer_matches_the_file() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "pub fn shared() -> u8 { 1 }\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "stale index", "shared returns one").await;
    let root = saispace_core::db::memory_anchors::root_key(repo.path());
    let symbol = db
        .symbol_id(&root, "src/lib.rs", "shared")
        .await
        .expect("symbol")
        .expect("indexed");

    repo.write("src/lib.rs", "pub fn shared() -> u8 { 2 }\n");
    assert!(
        db.add_symbol_anchor(id, symbol, AnchorKind::Body)
            .await
            .is_err(),
        "the index still describes the old body"
    );
}
