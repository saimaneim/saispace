//! Git anchors: a memory that names a file records the commit it was written
//! at, and a later read tells whether that file moved or disappeared.

use saispace_core::Db;
use saispace_core::models::{AnchorState, MemoryKind, MemoryScope, SaveMemoryInput};
use std::process::Command;

fn git(dir: &std::path::Path, args: &[&str]) -> String {
    let mut command = Command::new("git");
    command
        .args(["-c", "commit.gpgSign=false"])
        .args(["-c", "core.hooksPath=.git/no-hooks"])
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com");
    for var in saispace_core::git_history::REPO_ENV_VARS {
        command.env_remove(var);
    }
    let output = command.output().expect("git");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn init_repo(dir: &std::path::Path) -> String {
    git(dir, &["init", "-q"]);
    std::fs::write(dir.join("app.rs"), "fn main() {}\n").expect("write");
    git(dir, &["add", "."]);
    git(dir, &["commit", "-qm", "first"]);
    git(dir, &["rev-parse", "HEAD"])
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
async fn a_staged_change_is_stale_even_when_the_worktree_is_restored() {
    let repo = tempfile::tempdir().expect("tempdir");
    init_repo(repo.path());
    let db = Db::open(&repo.path().join("saispace.db"))
        .await
        .expect("db");
    let id = save_with_file(repo.path(), &db, "app.rs", "Entry point").await;

    // Stage a change, then put the committed bytes back in the worktree. The
    // worktree hash matches the anchor, but the next commit would not.
    std::fs::write(repo.path().join("app.rs"), "fn main() { run(); }\n").expect("edit");
    git(repo.path(), &["add", "app.rs"]);
    std::fs::write(repo.path().join("app.rs"), "fn main() {}\n").expect("restore");

    let states = db.anchor_states(&[id]).await.expect("states");
    assert_eq!(states.get(&id), Some(&AnchorState::Stale));
}

#[tokio::test]
async fn a_staged_change_blocks_a_commit_backed_reanchor() {
    let repo = tempfile::tempdir().expect("tempdir");
    init_repo(repo.path());
    let db_dir = tempfile::tempdir().expect("db dir");
    let db = Db::open(&db_dir.path().join("saispace.db"))
        .await
        .expect("db");
    let id = save_with_file(repo.path(), &db, "app.rs", "Entry point").await;

    // Stage B, restore A in the worktree: the bytes match the anchor, but the
    // next commit would not.
    std::fs::write(repo.path().join("app.rs"), "fn main() { run(); }\n").expect("edit");
    git(repo.path(), &["add", "app.rs"]);
    std::fs::write(repo.path().join("app.rs"), "fn main() {}\n").expect("restore");

    assert!(
        db.reanchor_memory(id).await.is_err(),
        "a staged change must not count as refreshed"
    );
    let states = db.anchor_states(&[id]).await.expect("states");
    assert_eq!(states.get(&id), Some(&AnchorState::Stale));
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
async fn an_oversized_commit_anchor_stays_fresh_through_git() {
    let repo = tempfile::tempdir().expect("tempdir");
    init_repo(repo.path());
    let db = Db::open(&repo.path().join("saispace.db"))
        .await
        .expect("db");
    let oversized = usize::try_from(saispace_core::db::memory_anchors::MAX_ANCHOR_FILE_BYTES)
        .expect("limit")
        + 1;

    std::fs::write(repo.path().join("big.rs"), vec![0_u8; oversized]).expect("write");
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-qm", "big"]);
    let id = save_with_file(repo.path(), &db, "big.rs", "Big file").await;

    let states = db.anchor_states(&[id]).await.expect("states");
    assert_eq!(states.get(&id), Some(&AnchorState::Fresh), "{states:?}");

    // A committed replacement is verifiable through Git without reading the
    // whole file again; the old baseline must not outlive it.
    std::fs::write(repo.path().join("big.rs"), vec![1_u8; oversized + 1]).expect("write");
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-qm", "bigger"]);
    let refreshed = db.reanchor_memory(id).await.expect("reanchor");
    assert_eq!(refreshed, 1);
    let states = db.anchor_states(&[id]).await.expect("states");
    assert_eq!(states.get(&id), Some(&AnchorState::Fresh), "{states:?}");
}

#[tokio::test]
async fn an_inferred_oversized_clean_file_keeps_the_commit_baseline() {
    let repo = tempfile::tempdir().expect("tempdir");
    init_repo(repo.path());
    let db = Db::open(&repo.path().join("saispace.db"))
        .await
        .expect("db");
    let oversized = usize::try_from(saispace_core::db::memory_anchors::MAX_ANCHOR_FILE_BYTES)
        .expect("limit")
        + 1;
    std::fs::create_dir_all(repo.path().join("src")).expect("mkdir");
    std::fs::write(repo.path().join("src/big.rs"), vec![0_u8; oversized]).expect("write");
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-qm", "big"]);

    // No explicit --file: the text names the file, so the anchor is inferred.
    let memory = db
        .save_memory(SaveMemoryInput {
            project_id: None,
            project_name: None,
            kind: MemoryKind::Decision,
            title: "Big file".to_string(),
            content: "See src/big.rs for the entry point.".to_string(),
            topic_key: None,
        })
        .await
        .expect("save");
    db.anchor_memory(memory.id, repo.path(), &[])
        .await
        .expect("anchor");

    let anchors = db.memory_anchors(memory.id).await.expect("anchors");
    assert_eq!(anchors.len(), 1, "{anchors:?}");
    assert_eq!(anchors[0].baseline_kind, "commit");
    assert_eq!(
        db.anchor_states(&[memory.id])
            .await
            .expect("states")
            .get(&memory.id),
        Some(&AnchorState::Fresh)
    );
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
async fn a_legacy_symlink_anchor_refreshes_to_link_identity() {
    let repo = tempfile::tempdir().expect("tempdir");
    init_repo(repo.path());
    std::os::unix::fs::symlink("app.rs", repo.path().join("link.rs")).expect("symlink");
    git(repo.path(), &["add", "link.rs"]);
    git(repo.path(), &["commit", "-qm", "link"]);
    let head = git(repo.path(), &["rev-parse", "HEAD"]);
    let link_blob = git(repo.path(), &["rev-parse", "HEAD:link.rs"]);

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

    let states = db.anchor_states(&[memory.id]).await.expect("states");
    assert_eq!(
        states.get(&memory.id),
        Some(&AnchorState::Fresh),
        "an unchanged legacy link is still fresh"
    );

    db.reanchor_memory(memory.id).await.expect("reanchor");
    let anchors = db.memory_anchors(memory.id).await.expect("anchors");
    assert_eq!(anchors[0].baseline_kind, "symlink");
    let states = db.anchor_states(&[memory.id]).await.expect("states");
    assert_eq!(states.get(&memory.id), Some(&AnchorState::Fresh));
}

#[tokio::test]
async fn stale_list_breaks_timestamp_ties_by_path() {
    let repo = tempfile::tempdir().expect("tempdir");
    init_repo(repo.path());
    std::fs::write(repo.path().join("other.rs"), "fn other() {}\n").expect("write");
    git(repo.path(), &["add", "other.rs"]);
    git(repo.path(), &["commit", "-qm", "other"]);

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

#[cfg(unix)]
#[tokio::test]
async fn a_symlink_keeps_the_name_the_memory_used() {
    let repo = tempfile::tempdir().expect("tempdir");
    init_repo(repo.path());
    std::fs::create_dir_all(repo.path().join("src")).expect("src");
    std::fs::write(repo.path().join("src/real.rs"), "fn real() {}\n").expect("write");
    std::fs::write(repo.path().join("src/copy.rs"), "fn real() {}\n").expect("write");
    std::os::unix::fs::symlink("real.rs", repo.path().join("src/link.rs")).expect("symlink");
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-qm", "link"]);

    let db = Db::open(&repo.path().join("saispace.db"))
        .await
        .expect("db");
    let memory = db
        .save_memory(SaveMemoryInput {
            project_id: None,
            project_name: None,
            kind: MemoryKind::Decision,
            title: "Linked file".to_string(),
            content: "See src/link.rs for details.".to_string(),
            topic_key: None,
        })
        .await
        .expect("save");
    db.anchor_memory(memory.id, repo.path(), &[])
        .await
        .expect("anchor");
    let anchors = db.memory_anchors(memory.id).await.expect("anchors");
    assert_eq!(anchors[0].file_path, "src/link.rs");

    std::fs::write(repo.path().join("src/real.rs"), "fn real() { edited(); }\n").expect("edit");
    let states = db.anchor_states(&[memory.id]).await.expect("states");
    assert_eq!(
        states.get(&memory.id),
        Some(&AnchorState::Stale),
        "editing the target behind a link changes the anchor"
    );

    std::fs::write(repo.path().join("src/copy.rs"), "fn real() { edited(); }\n").expect("copy");
    db.anchor_memory(memory.id, repo.path(), &[])
        .await
        .expect("re-anchor");
    std::fs::remove_file(repo.path().join("src/link.rs")).expect("remove link");
    std::os::unix::fs::symlink("copy.rs", repo.path().join("src/link.rs")).expect("retarget");
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-qm", "retarget"]);
    let states = db.anchor_states(&[memory.id]).await.expect("states");
    assert_eq!(
        states.get(&memory.id),
        Some(&AnchorState::Stale),
        "identical bytes behind a different link are a different file"
    );

    std::fs::remove_file(repo.path().join("src/copy.rs")).expect("remove target");
    let states = db.anchor_states(&[memory.id]).await.expect("states");
    assert_eq!(
        states.get(&memory.id),
        Some(&AnchorState::Orphaned),
        "a dangling link is orphaned"
    );
    assert!(db.reanchor_memory(memory.id).await.is_err());
    assert_eq!(
        db.memory_anchors(memory.id).await.expect("anchors").len(),
        1
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_regular_file_can_replace_a_tracked_symlink() {
    let repo = tempfile::tempdir().expect("tempdir");
    init_repo(repo.path());
    std::fs::write(repo.path().join("src_target.rs"), "fn target() {}\n").expect("write");
    std::os::unix::fs::symlink("src_target.rs", repo.path().join("src_link.rs")).expect("symlink");
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-qm", "link"]);

    let db = Db::open(&repo.path().join("saispace.db"))
        .await
        .expect("db");
    let id = save_with_file(repo.path(), &db, "src_link.rs", "Link").await;
    std::fs::remove_file(repo.path().join("src_link.rs")).expect("remove link");
    std::fs::write(repo.path().join("src_link.rs"), "fn regular() {}\n").expect("regular");
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-qm", "regular"]);

    assert_eq!(db.reanchor_memory(id).await.expect("reanchor"), 1);
    let anchors = db.memory_anchors(id).await.expect("anchors");
    assert_eq!(anchors[0].baseline_kind, "commit");
    assert_eq!(
        db.anchor_states(&[id]).await.expect("states")[&id],
        AnchorState::Fresh
    );
}

#[cfg(unix)]
#[tokio::test]
async fn file_verdicts_do_not_depend_on_batch_membership() {
    use std::os::unix::fs::PermissionsExt;

    let repo = tempfile::tempdir().expect("tempdir");
    init_repo(repo.path());
    let db = Db::open(&repo.path().join("saispace.db"))
        .await
        .expect("db");
    let alone = save_with_file(repo.path(), &db, "app.rs", "Alone").await;
    let companion = db
        .save_memory(SaveMemoryInput {
            project_id: None,
            project_name: None,
            kind: MemoryKind::Decision,
            title: "Companion".to_string(),
            content: "Same file, no blob.".to_string(),
            topic_key: None,
        })
        .await
        .expect("save");
    let head = git(repo.path(), &["rev-parse", "HEAD"]);
    let root = saispace_core::db::memory_anchors::root_key(repo.path());
    sqlx::query(
        "INSERT INTO memory_anchors
           (memory_id, repo_root, file_path, anchor_commit, blob_sha, baseline_kind,
            origin, staleness_state, created_at)
         VALUES (?1, ?2, 'app.rs', ?3, NULL, 'commit', 'explicit', 'fresh', 'now')",
    )
    .bind(companion.id)
    .bind(&root)
    .bind(&head)
    .execute(db.pool())
    .await
    .expect("blobless anchor");

    let mut permissions = std::fs::metadata(repo.path().join("app.rs"))
        .expect("metadata")
        .permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(repo.path().join("app.rs"), permissions).expect("chmod");

    let alone_state = db
        .anchor_states(&[alone])
        .await
        .expect("alone")
        .remove(&alone);
    let together = db
        .anchor_states(&[alone, companion.id])
        .await
        .expect("together");
    assert_eq!(alone_state, Some(AnchorState::Stale));
    assert_eq!(together.get(&alone), Some(&AnchorState::Stale));
}

#[tokio::test]
async fn restoring_the_saved_content_after_head_advances_stays_fresh() {
    let repo = tempfile::tempdir().expect("tempdir");
    init_repo(repo.path());
    let db = Db::open(&repo.path().join("saispace.db"))
        .await
        .expect("db");
    let id = save_with_file(repo.path(), &db, "app.rs", "Entry point").await;

    std::fs::write(repo.path().join("app.rs"), "fn main() { later(); }\n").expect("edit");
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-qm", "later"]);
    std::fs::write(repo.path().join("app.rs"), "fn main() {}\n").expect("restore");

    let states = db.anchor_states(&[id]).await.expect("states");
    assert_eq!(states.get(&id), Some(&AnchorState::Fresh));
}

#[tokio::test]
async fn a_reanchor_keeps_a_dirty_commit_anchor_instead_of_storing_head() {
    let repo = tempfile::tempdir().expect("tempdir");
    init_repo(repo.path());
    let db = Db::open(&repo.path().join("saispace.db"))
        .await
        .expect("db");
    let id = save_with_file(repo.path(), &db, "app.rs", "Entry point").await;
    let before = db.memory_anchors(id).await.expect("anchors");
    assert_eq!(before.len(), 1, "{before:?}");
    assert_eq!(before[0].baseline_kind, "commit");

    // A dirty worktree differs from HEAD: storing the HEAD blob would report
    // a refresh that the next live check still calls stale.
    std::fs::write(repo.path().join("app.rs"), "fn main() { run(); }\n").expect("edit");
    assert!(
        db.reanchor_memory(id).await.is_err(),
        "a dirty commit anchor cannot be refreshed"
    );

    let after = db.memory_anchors(id).await.expect("anchors");
    assert_eq!(after.len(), 1, "{after:?}");
    assert_eq!(after[0].anchor_commit, before[0].anchor_commit);
    assert_eq!(after[0].blob_sha, before[0].blob_sha);
    let states = db.anchor_states(&[id]).await.expect("states");
    assert_eq!(states.get(&id), Some(&AnchorState::Stale));
}

#[tokio::test]
async fn an_untracked_legacy_file_is_never_fresh() {
    let repo = tempfile::tempdir().expect("tempdir");
    init_repo(repo.path());
    std::fs::write(repo.path().join("notes.txt"), "notes\n").expect("write");
    let db = Db::open(&repo.path().join("saispace.db"))
        .await
        .expect("db");
    let memory = db
        .save_memory(SaveMemoryInput {
            project_id: None,
            project_name: None,
            kind: MemoryKind::Note,
            title: "Notes".to_string(),
            content: "notes.txt".to_string(),
            topic_key: None,
        })
        .await
        .expect("save");
    let head = git(repo.path(), &["rev-parse", "HEAD"]);
    sqlx::query(
        "INSERT INTO memory_anchors
           (memory_id, repo_root, file_path, anchor_commit, blob_sha, baseline_kind,
            origin, staleness_state, created_at)
         VALUES (?1, ?2, 'notes.txt', ?3, NULL, 'commit', 'explicit', 'fresh', 'now')",
    )
    .bind(memory.id)
    .bind(saispace_core::db::memory_anchors::root_key(repo.path()))
    .bind(&head)
    .execute(db.pool())
    .await
    .expect("legacy anchor");

    let states = db.anchor_states(&[memory.id]).await.expect("states");
    assert_eq!(states.get(&memory.id), Some(&AnchorState::Stale));
    assert_eq!(db.stale_anchors(5).await.expect("stale").len(), 1);
}

#[cfg(unix)]
#[tokio::test]
async fn a_mode_change_on_a_unicode_path_is_stale() {
    use std::os::unix::fs::PermissionsExt;

    let repo = tempfile::tempdir().expect("tempdir");
    init_repo(repo.path());
    std::fs::write(repo.path().join("café.sh"), "#!/bin/sh\n").expect("write");
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-qm", "script"]);
    let db = Db::open(&repo.path().join("saispace.db"))
        .await
        .expect("db");
    let id = save_with_file(repo.path(), &db, "café.sh", "Script").await;

    let mut permissions = std::fs::metadata(repo.path().join("café.sh"))
        .expect("metadata")
        .permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(repo.path().join("café.sh"), permissions).expect("chmod");

    let states = db.anchor_states(&[id]).await.expect("states");
    assert_eq!(states.get(&id), Some(&AnchorState::Stale));
    assert_eq!(db.stale_anchors(5).await.expect("stale").len(), 1);
}

#[cfg(unix)]
#[tokio::test]
async fn retargeting_a_directory_symlink_is_stale() {
    let repo = tempfile::tempdir().expect("tempdir");
    init_repo(repo.path());
    std::fs::create_dir_all(repo.path().join("src/v1")).expect("v1");
    std::fs::create_dir_all(repo.path().join("src/v2")).expect("v2");
    std::fs::write(repo.path().join("src/v1/lib.rs"), "fn same() {}\n").expect("v1 file");
    std::fs::write(repo.path().join("src/v2/lib.rs"), "fn same() {}\n").expect("v2 file");
    std::os::unix::fs::symlink("v1", repo.path().join("src/current")).expect("symlink");
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-qm", "links"]);

    let db = Db::open(&repo.path().join("saispace.db"))
        .await
        .expect("db");
    let memory = db
        .save_memory(SaveMemoryInput {
            project_id: None,
            project_name: None,
            kind: MemoryKind::Decision,
            title: "Current".to_string(),
            content: "See src/current/lib.rs for details.".to_string(),
            topic_key: None,
        })
        .await
        .expect("save");
    db.anchor_memory(memory.id, repo.path(), &[])
        .await
        .expect("anchor");
    let anchors = db.memory_anchors(memory.id).await.expect("anchors");
    assert_eq!(anchors[0].file_path, "src/current/lib.rs");

    std::fs::remove_file(repo.path().join("src/current")).expect("unlink");
    std::os::unix::fs::symlink("v2", repo.path().join("src/current")).expect("retarget");
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-qm", "retarget"]);
    assert_eq!(
        db.anchor_states(&[memory.id])
            .await
            .expect("states")
            .get(&memory.id),
        Some(&AnchorState::Stale),
        "identical bytes through a different directory link are stale"
    );
}

#[tokio::test]
async fn a_crlf_save_does_not_claim_the_lf_blob_when_git_keeps_line_endings() {
    let repo = tempfile::tempdir().expect("tempdir");
    git(repo.path(), &["init", "-q"]);
    std::fs::write(repo.path().join(".gitattributes"), "*.rs -text\n").expect("attributes");
    std::fs::create_dir_all(repo.path().join("src")).expect("mkdir");
    std::fs::write(repo.path().join("src/app.rs"), "fn main() {\n}\n").expect("write");
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-qm", "first"]);

    let db = Db::open(&repo.path().join("saispace.db"))
        .await
        .expect("db");

    // The memory captures a CRLF worktree; `-text` means Git would store it
    // as-is, so the committed LF blob must not become its baseline even though
    // the only difference is line endings.
    std::fs::write(repo.path().join("src/app.rs"), "fn main() {\r\n}\r\n").expect("crlf");
    let memory = db
        .save_memory(SaveMemoryInput {
            project_id: None,
            project_name: None,
            kind: MemoryKind::Decision,
            title: "Entry point".to_string(),
            content: "See src/app.rs for the entry point.".to_string(),
            topic_key: None,
        })
        .await
        .expect("save");
    db.anchor_memory(memory.id, repo.path(), &[])
        .await
        .expect("anchor");
    let anchors = db.memory_anchors(memory.id).await.expect("anchors");
    assert_eq!(anchors.len(), 1);
    assert_eq!(
        anchors[0].baseline_kind, "worktree",
        "the clean filter would keep CRLF"
    );

    std::fs::write(repo.path().join("src/app.rs"), "fn main() {\n}\n").expect("restore");
    assert_eq!(
        db.anchor_states(&[memory.id])
            .await
            .expect("states")
            .get(&memory.id),
        Some(&AnchorState::Stale)
    );
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_non_utf8_changed_name_does_not_mark_a_lookalike_stale() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let repo = tempfile::tempdir().expect("tempdir");
    git(repo.path(), &["init", "-q"]);
    let lookalike = "caf\u{FFFD}.rs";
    std::fs::write(repo.path().join(lookalike), "fn kept() {}\n").expect("lookalike");
    let raw_name = OsStr::from_bytes(b"caf\xe9.rs");
    std::fs::write(repo.path().join(raw_name), "fn changed() {}\n").expect("raw name");
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-qm", "first"]);

    let db = Db::open(&repo.path().join("saispace.db"))
        .await
        .expect("db");
    let id = save_with_file(repo.path(), &db, lookalike, "Kept file").await;

    // Lossy decoding would turn this name into the lookalike above.
    std::fs::write(repo.path().join(raw_name), "fn changed() { 2 }\n").expect("edit raw name");
    assert_eq!(
        db.anchor_states(&[id]).await.expect("states").get(&id),
        Some(&AnchorState::Fresh)
    );
}

#[cfg(unix)]
#[tokio::test]
async fn retargeting_an_intermediate_symlink_is_stale() {
    let repo = tempfile::tempdir().expect("tempdir");
    init_repo(repo.path());
    std::fs::write(repo.path().join("v1.rs"), "fn same() {}\n").expect("v1");
    std::fs::write(repo.path().join("v2.rs"), "fn same() {}\n").expect("v2");
    std::os::unix::fs::symlink("v1.rs", repo.path().join("selected.rs")).expect("selected");
    std::os::unix::fs::symlink("selected.rs", repo.path().join("current.rs")).expect("current");
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-qm", "links"]);

    let db = Db::open(&repo.path().join("saispace.db"))
        .await
        .expect("db");
    let id = save_with_file(repo.path(), &db, "current.rs", "Current").await;
    assert_eq!(
        db.anchor_states(&[id]).await.expect("states").get(&id),
        Some(&AnchorState::Fresh)
    );

    std::fs::remove_file(repo.path().join("selected.rs")).expect("unlink");
    std::os::unix::fs::symlink("v2.rs", repo.path().join("selected.rs")).expect("retarget");
    assert_eq!(
        db.anchor_states(&[id]).await.expect("states").get(&id),
        Some(&AnchorState::Stale),
        "identical bytes through a retargeted intermediate link are stale"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_staged_symlink_retarget_is_stale() {
    use std::os::unix::fs::symlink;

    let repo = tempfile::tempdir().expect("tempdir");
    init_repo(repo.path());
    std::fs::write(repo.path().join("one.rs"), "fn one() {}\n").expect("one");
    std::fs::write(repo.path().join("two.rs"), "fn two() {}\n").expect("two");
    symlink("one.rs", repo.path().join("link.rs")).expect("link");
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-qm", "link"]);

    let db = Db::open(&repo.path().join("saispace.db"))
        .await
        .expect("db");
    let id = save_with_file(repo.path(), &db, "link.rs", "Link").await;
    assert_eq!(
        db.anchor_states(&[id]).await.expect("states").get(&id),
        Some(&AnchorState::Fresh)
    );

    // Stage a retarget, then put the saved link back in the worktree.
    std::fs::remove_file(repo.path().join("link.rs")).expect("unlink");
    symlink("two.rs", repo.path().join("link.rs")).expect("retarget");
    git(repo.path(), &["add", "link.rs"]);
    std::fs::remove_file(repo.path().join("link.rs")).expect("unlink");
    symlink("one.rs", repo.path().join("link.rs")).expect("restore");

    assert_eq!(
        db.anchor_states(&[id]).await.expect("states").get(&id),
        Some(&AnchorState::Stale)
    );
}

#[cfg(unix)]
#[tokio::test]
async fn an_unstaged_symlink_retarget_can_be_anchored() {
    use std::os::unix::fs::symlink;

    let repo = tempfile::tempdir().expect("tempdir");
    init_repo(repo.path());
    std::fs::write(repo.path().join("one.rs"), "fn one() {}\n").expect("one");
    std::fs::write(repo.path().join("two.rs"), "fn two() {}\n").expect("two");
    symlink("one.rs", repo.path().join("link.rs")).expect("link");
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-qm", "link"]);

    // Retarget in the worktree only, then anchor what the memory now sees.
    std::fs::remove_file(repo.path().join("link.rs")).expect("unlink");
    symlink("two.rs", repo.path().join("link.rs")).expect("retarget");
    let db = Db::open(&repo.path().join("saispace.db"))
        .await
        .expect("db");
    let id = save_with_file(repo.path(), &db, "link.rs", "Link").await;
    assert_eq!(
        db.anchor_states(&[id]).await.expect("states").get(&id),
        Some(&AnchorState::Fresh)
    );
}

#[tokio::test]
async fn an_assume_unchanged_oversized_file_is_not_fresh() {
    let repo = tempfile::tempdir().expect("tempdir");
    init_repo(repo.path());
    let oversized = usize::try_from(saispace_core::db::memory_anchors::MAX_ANCHOR_FILE_BYTES)
        .expect("limit")
        + 1;
    std::fs::write(repo.path().join("big.rs"), vec![0_u8; oversized]).expect("write");
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-qm", "big"]);

    let db = Db::open(&repo.path().join("saispace.db"))
        .await
        .expect("db");
    let id = save_with_file(repo.path(), &db, "big.rs", "Big file").await;
    assert_eq!(
        db.anchor_states(&[id]).await.expect("states").get(&id),
        Some(&AnchorState::Fresh)
    );

    // Git now hides worktree edits for this path; the commit diff is empty.
    git(
        repo.path(),
        &["update-index", "--assume-unchanged", "big.rs"],
    );
    std::fs::write(repo.path().join("big.rs"), vec![1_u8; oversized]).expect("edit");
    assert_eq!(
        db.anchor_states(&[id]).await.expect("states").get(&id),
        Some(&AnchorState::Stale),
        "an index flag may not verify the committed blob"
    );
}
