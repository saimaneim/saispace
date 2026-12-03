mod support;

use saispace_core::anchor::AnchorKind;
use support::{Repo, anchor, db, index, memory, status};

fn root(repo: &Repo) -> String {
    repo.path()
        .canonicalize()
        .expect("canonical")
        .to_string_lossy()
        .to_string()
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
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(self.path())
            .args(["rev-parse", "HEAD"])
            .output()
            .expect("git");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }
}
