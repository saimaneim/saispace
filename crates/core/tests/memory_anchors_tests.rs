//! Git anchors: a memory that names a file records the commit it was written
//! at, and a later read tells whether that file moved or disappeared.

use saispace_core::Db;
use saispace_core::models::{AnchorState, MemoryKind, MemoryScope, SaveMemoryInput};
use std::process::Command;

fn init_repo(dir: &std::path::Path) -> String {
    let run = |args: &[&str]| {
        let status = Command::new("git")
            .args(args)
            .current_dir(dir)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .status()
            .expect("git");
        assert!(status.success(), "git {args:?}");
    };
    run(&["init", "-q"]);
    std::fs::write(dir.join("app.rs"), "fn main() {}\n").expect("write");
    run(&["add", "."]);
    run(&["commit", "-qm", "first"]);
    let out = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(dir)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .expect("rev-parse");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

async fn save_with_file(dir: &std::path::Path, db: &Db, file: &str, title: &str) -> uuid::Uuid {
    let memory = db
        .save_memory(SaveMemoryInput {
            project_id: None,
            project_name: None,
            kind: MemoryKind::Decision,
            title: title.to_string(),
            content: "See app.rs for the entry point.".to_string(),
            topic_key: None,
        })
        .await
        .expect("save");
    db.anchor_memory(memory.id, dir, &[file.to_string()])
        .await
        .expect("anchor");
    memory.id
}

#[tokio::test]
async fn a_memory_goes_stale_when_its_file_changes() {
    let repo = tempfile::tempdir().expect("tempdir");
    init_repo(repo.path());
    let db = Db::open(&repo.path().join("saispace.db"))
        .await
        .expect("db");

    let id = save_with_file(repo.path(), &db, "app.rs", "Entry point").await;
    let anchors = db.memory_anchors(id).await.expect("anchors");
    assert_eq!(anchors.len(), 1, "{anchors:?}");
    assert_eq!(anchors[0].file_path, "app.rs");

    // Nothing moved yet.
    let states = db.anchor_states(&[id]).await.expect("states");
    assert_eq!(states.get(&id), Some(&AnchorState::Fresh));

    std::fs::write(repo.path().join("app.rs"), "fn main() { run(); }\n").expect("edit");
    let states = db.anchor_states(&[id]).await.expect("states");
    assert_eq!(states.get(&id), Some(&AnchorState::Stale));

    let stale = db.stale_anchors(10).await.expect("list");
    assert_eq!(stale.len(), 1, "{stale:?}");
    assert_eq!(stale[0].state, AnchorState::Stale);

    // The search result carries the state and is demoted, not hidden.
    db.save_memory(SaveMemoryInput {
        project_id: None,
        project_name: None,
        kind: MemoryKind::Decision,
        title: "Entry point notes".to_string(),
        content: "The entry point lives in app.rs.".to_string(),
        topic_key: None,
    })
    .await
    .expect("second");
    let hits = db
        .search_scoped("entry point", MemoryScope::All, Some(5))
        .await
        .expect("search");
    let hit = hits.iter().find(|h| h.id == id).expect("hit");
    assert_eq!(hit.anchor.as_deref(), Some("stale"));
}

#[tokio::test]
async fn a_deleted_file_is_orphaned_and_a_reanchor_clears_it() {
    let repo = tempfile::tempdir().expect("tempdir");
    init_repo(repo.path());
    let db = Db::open(&repo.path().join("saispace.db"))
        .await
        .expect("db");
    let id = save_with_file(repo.path(), &db, "app.rs", "Entry point").await;

    std::fs::rename(repo.path().join("app.rs"), repo.path().join("main.rs")).expect("move");
    let states = db.anchor_states(&[id]).await.expect("states");
    assert_eq!(states.get(&id), Some(&AnchorState::Orphaned));
    assert!(
        db.reanchor_memory(id).await.is_err(),
        "nothing left to anchor"
    );

    std::fs::write(repo.path().join("app.rs"), "fn main() {}\n").expect("back");
    let files = db.reanchor_memory(id).await.expect("reanchor");
    assert_eq!(files, 1);
    let states = db.anchor_states(&[id]).await.expect("states");
    assert_eq!(states.get(&id), Some(&AnchorState::Fresh));
}

#[tokio::test]
async fn paths_in_the_text_are_found_and_absolute_ones_ignored() {
    let repo = tempfile::tempdir().expect("tempdir");
    init_repo(repo.path());
    std::fs::create_dir_all(repo.path().join("src/db")).expect("dir");
    std::fs::write(repo.path().join("src/db/store.rs"), "// store\n").expect("write");
    let db = Db::open(&repo.path().join("saispace.db"))
        .await
        .expect("db");

    let memory = db
        .save_memory(SaveMemoryInput {
            project_id: None,
            project_name: None,
            kind: MemoryKind::Bugfix,
            title: "Store lock".to_string(),
            content: "Look at src/db/store.rs and /etc/passwd and https://x.dev/a.rs".to_string(),
            topic_key: None,
        })
        .await
        .expect("save");
    db.anchor_memory(memory.id, repo.path(), &[])
        .await
        .expect("anchor");
    let anchors = db.memory_anchors(memory.id).await.expect("anchors");
    let files: Vec<&str> = anchors.iter().map(|a| a.file_path.as_str()).collect();
    assert_eq!(files, ["src/db/store.rs"], "{files:?}");
}

#[tokio::test]
async fn outside_a_repository_nothing_is_anchored_and_the_save_works() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("saispace.db")).await.expect("db");
    let memory = db
        .save_memory(SaveMemoryInput {
            project_id: None,
            project_name: None,
            kind: MemoryKind::Note,
            title: "Plain note".to_string(),
            content: "No repo here.".to_string(),
            topic_key: None,
        })
        .await
        .expect("save");
    let id = memory.id;
    db.anchor_memory(id, dir.path(), &["app.rs".to_string()])
        .await
        .expect("anchor is a no-op");
    let anchors = db.memory_anchors(id).await.expect("anchors");
    assert_eq!(anchors.len(), 0, "{anchors:?}");
}

#[tokio::test]
async fn memories_sharing_a_file_reach_each_other_one_hop_away() {
    let repo = tempfile::tempdir().expect("tempdir");
    init_repo(repo.path());
    std::fs::write(repo.path().join("settings.rs"), "// settings\n").expect("write");
    let db = Db::open(&repo.path().join("saispace.db"))
        .await
        .expect("db");

    let first = db
        .save_memory(SaveMemoryInput {
            project_id: None,
            project_name: None,
            kind: MemoryKind::Decision,
            title: "Retries live in settings".to_string(),
            content: "The retry budget is set in settings.rs.".to_string(),
            topic_key: None,
        })
        .await
        .expect("first");
    db.anchor_memory(first.id, repo.path(), &["settings.rs".to_string()])
        .await
        .expect("anchor first");

    // A second memory about the same file, with wording the first lacks.
    let second = db
        .save_memory(SaveMemoryInput {
            project_id: None,
            project_name: None,
            kind: MemoryKind::Bugfix,
            title: "Backoff doubles".to_string(),
            content: "Exponential backoff caps at one minute.".to_string(),
            topic_key: None,
        })
        .await
        .expect("second");
    db.anchor_memory(second.id, repo.path(), &["settings.rs".to_string()])
        .await
        .expect("anchor second");

    let hits = db
        .search_scoped("retry budget", MemoryScope::All, Some(5))
        .await
        .expect("search");
    let ids: Vec<uuid::Uuid> = hits.iter().map(|h| h.id).collect();
    assert_eq!(ids.first(), Some(&first.id), "{ids:?}");
    assert!(ids.contains(&second.id), "neighbor missing: {ids:?}");

    // A superseded neighbor never comes back through the hop.
    let third = db
        .save_memory(SaveMemoryInput {
            project_id: None,
            project_name: None,
            kind: MemoryKind::Note,
            title: "Old backoff note".to_string(),
            content: "Old wording about settings.rs.".to_string(),
            topic_key: None,
        })
        .await
        .expect("third");
    db.anchor_memory(third.id, repo.path(), &["settings.rs".to_string()])
        .await
        .expect("anchor third");
    db.supersede_memory(third.id, second.id)
        .await
        .expect("supersede");
    let hits = db
        .search_scoped("retry budget", MemoryScope::All, Some(8))
        .await
        .expect("search");
    assert!(
        !hits.iter().any(|h| h.id == third.id),
        "superseded neighbor came back"
    );
}

#[tokio::test]
async fn a_reanchor_keeps_each_file_in_its_own_repository() {
    let first = tempfile::tempdir().expect("tempdir");
    let second = tempfile::tempdir().expect("tempdir");
    init_repo(first.path());
    init_repo(second.path());
    let db = Db::open(&first.path().join("saispace.db"))
        .await
        .expect("db");
    let id = save_with_file(first.path(), &db, "app.rs", "Entry point").await;
    db.add_file_anchor(id, second.path(), "app.rs")
        .await
        .expect("second anchor");

    assert_eq!(db.reanchor_memory(id).await.expect("reanchor"), 2);
    let anchors = db.memory_anchors(id).await.expect("anchors");
    let roots: std::collections::BTreeSet<_> =
        anchors.into_iter().map(|anchor| anchor.repo_root).collect();
    let expected: std::collections::BTreeSet<_> = [first.path(), second.path()]
        .into_iter()
        .map(saispace_core::db::memory_anchors::root_key)
        .collect();
    assert_eq!(roots, expected);
}

#[cfg(unix)]
#[tokio::test]
async fn a_symlink_anchor_is_refreshed_as_a_worktree_baseline() {
    let repo = tempfile::tempdir().expect("tempdir");
    init_repo(repo.path());
    std::os::unix::fs::symlink("app.rs", repo.path().join("link.rs")).expect("symlink");
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .args(args)
            .current_dir(repo.path())
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .output()
            .expect("git");
        assert!(output.status.success(), "git {args:?}");
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    };
    git(&["add", "link.rs"]);
    git(&["commit", "-qm", "link"]);
    let head = git(&["rev-parse", "HEAD"]);
    let link_blob = git(&["rev-parse", "HEAD:link.rs"]);

    let db = Db::open(&repo.path().join("saispace.db"))
        .await
        .expect("db");
    let memory = db
        .save_memory(SaveMemoryInput {
            project_id: None,
            project_name: None,
            kind: MemoryKind::Decision,
            title: "Link".to_string(),
            content: "See app.rs through a link.".to_string(),
            topic_key: None,
        })
        .await
        .expect("save");
    // A legacy anchor recorded the symlink's tree blob, not the target bytes.
    sqlx::query(
        "INSERT INTO memory_anchors
           (memory_id, repo_root, file_path, anchor_commit, blob_sha, baseline_kind,
            origin, staleness_state, created_at)
         VALUES (?1, ?2, 'link.rs', ?3, ?4, 'commit', 'explicit', 'fresh', 'now')",
    )
    .bind(memory.id)
    .bind(saispace_core::db::memory_anchors::root_key(repo.path()))
    .bind(&head)
    .bind(&link_blob)
    .execute(db.pool())
    .await
    .expect("legacy anchor");

    db.reanchor_memory(memory.id).await.expect("reanchor");
    let anchors = db.memory_anchors(memory.id).await.expect("anchors");
    assert_eq!(anchors[0].baseline_kind, "worktree");
    let states = db.anchor_states(&[memory.id]).await.expect("states");
    assert_eq!(states.get(&memory.id), Some(&AnchorState::Fresh));
}

#[tokio::test]
async fn stale_list_breaks_timestamp_ties_by_path() {
    let repo = tempfile::tempdir().expect("tempdir");
    init_repo(repo.path());
    std::fs::write(repo.path().join("other.rs"), "fn other() {}\n").expect("write");
    let status = Command::new("git")
        .args(["add", "other.rs"])
        .current_dir(repo.path())
        .status()
        .expect("git add");
    assert!(status.success());
    let status = Command::new("git")
        .args(["commit", "-qm", "other"])
        .current_dir(repo.path())
        .env("GIT_AUTHOR_NAME", "test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .status()
        .expect("git commit");
    assert!(status.success());

    let db = Db::open(&repo.path().join("saispace.db"))
        .await
        .expect("db");
    let memory = db
        .save_memory(SaveMemoryInput {
            project_id: None,
            project_name: None,
            kind: MemoryKind::Decision,
            title: "Both files".to_string(),
            content: "See both.".to_string(),
            topic_key: None,
        })
        .await
        .expect("save");
    db.set_memory_anchors(
        memory.id,
        repo.path(),
        &["app.rs".to_string(), "other.rs".to_string()],
        "HEAD",
    )
    .await
    .expect("anchor");
    std::fs::write(repo.path().join("app.rs"), "fn main() { a(); }\n").expect("edit");
    std::fs::write(repo.path().join("other.rs"), "fn other() { b(); }\n").expect("edit");

    let first = db.stale_anchors(1).await.expect("first");
    let second = db.stale_anchors(1).await.expect("second");
    assert_eq!(first[0].file_path, second[0].file_path);
    assert_eq!(first[0].file_path, "app.rs");
}
