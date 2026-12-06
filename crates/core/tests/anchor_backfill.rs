mod support;

use saispace_core::Db;
use saispace_core::models::AnchorState;
use support::{Repo, db, index, memory, status};

async fn legacy_anchor(db: &Db, id: uuid::Uuid, repo: &Repo, file: &str) {
    let mut command = std::process::Command::new("git");
    command
        .arg("-C")
        .arg(repo.path())
        .args(["rev-parse", "HEAD"]);
    for var in saispace_core::git_history::REPO_ENV_VARS {
        command.env_remove(var);
    }
    let out = command.output().expect("git");
    assert!(
        out.status.success(),
        "rev-parse HEAD failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let head = String::from_utf8_lossy(&out.stdout).trim().to_string();
    assert!(!head.is_empty(), "rev-parse HEAD returned no revision");
    let root = repo.path().canonicalize().expect("root");
    db.set_memory_anchors(id, &root, &[file.to_string()], &head)
        .await
        .expect("legacy anchor");
}

#[tokio::test]
async fn backfill_keeps_file_anchor_when_symbol_moved() {
    let repo = Repo::new();
    repo.write("src/a.rs", "pub fn foo() -> u8 { 1 }\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let memory_id = memory(&db, "foo moved", "foo moves between files.").await;
    legacy_anchor(&db, memory_id, &repo, "src/a.rs").await;

    repo.remove("src/a.rs");
    repo.write("src/b.rs", "pub fn foo() -> u8 { 1 }\n");
    repo.commit("move");
    index(&db, &repo, false).await;

    let moved = db.backfill_file_anchors().await.expect("backfill");
    assert_eq!(moved, 0, "policy B must not resolve a moved symbol");
    let symbol_anchors: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM symbol_anchors")
        .fetch_one(db.pool())
        .await
        .expect("count");
    assert_eq!(symbol_anchors, 0, "no row may point at the new symbol");
    let file_anchors: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM memory_anchors")
        .fetch_one(db.pool())
        .await
        .expect("count");
    assert_eq!(file_anchors, 1, "the legacy file anchor stays");
}

#[tokio::test]
async fn backfill_prefers_the_qualified_name() {
    let repo = Repo::new();
    repo.write(
        "src/lib.rs",
        "struct Alpha; struct Beta;\nimpl Alpha { fn run() {} }\nimpl Beta { fn run() {} }\n",
    );
    repo.commit("first");
    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "runner", "Alpha::run starts the job").await;
    legacy_anchor(&db, id, &repo, "src/lib.rs").await;

    assert_eq!(db.backfill_file_anchors().await.expect("backfill"), 1);
    assert_eq!(status(&db, id).await[0].qualified_name, "Alpha::run");
}

#[tokio::test]
async fn backfill_skips_a_memory_that_names_two_symbols() {
    let repo = Repo::new();
    repo.write(
        "src/lib.rs",
        "struct Alpha; struct Beta;\nimpl Alpha { fn run() {} }\nimpl Beta { fn stop() {} }\n",
    );
    repo.commit("first");
    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "runner", "Alpha::run and stop").await;
    legacy_anchor(&db, id, &repo, "src/lib.rs").await;

    assert_eq!(db.backfill_file_anchors().await.expect("backfill"), 0);
}

#[tokio::test]
async fn backfill_seeds_a_body_anchor_only_when_the_file_is_unchanged() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "pub fn stable() -> u8 { 1 }\n");
    repo.commit("first");
    let db = db().await;
    index(&db, &repo, true).await;

    let unchanged = memory(&db, "stable", "stable returns one.").await;
    legacy_anchor(&db, unchanged, &repo, "src/lib.rs").await;
    assert_eq!(db.backfill_file_anchors().await.expect("backfill"), 1);

    // Anchor while the file still matches the commit, then edit it: the
    // guard must skip the changed bytes, not a dirty baseline.
    let changed = memory(&db, "changed", "stable returns two.").await;
    legacy_anchor(&db, changed, &repo, "src/lib.rs").await;
    repo.write("src/lib.rs", "pub fn stable() -> u8 { 3 }\n");
    index(&db, &repo, false).await;

    assert_eq!(
        db.backfill_file_anchors().await.expect("backfill"),
        0,
        "a changed file must keep its legacy anchor"
    );
    let symbol_anchors: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM symbol_anchors WHERE memory_id = ?1")
            .bind(changed)
            .fetch_one(db.pool())
            .await
            .expect("count");
    assert_eq!(symbol_anchors, 0);
    let file_anchors: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM memory_anchors WHERE memory_id = ?1")
            .bind(changed)
            .fetch_one(db.pool())
            .await
            .expect("count");
    assert_eq!(file_anchors, 1, "the legacy anchor stays");
}

#[tokio::test]
async fn backfill_skips_an_index_that_does_not_match_the_file() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "pub fn stable() -> u8 { 1 }\n");
    repo.commit("first");
    let db = db().await;
    index(&db, &repo, true).await;

    let id = memory(&db, "stable", "stable returns one.").await;
    legacy_anchor(&db, id, &repo, "src/lib.rs").await;

    // A digest that does not describe the file must not be promoted.
    sqlx::query("UPDATE symbol_parse_meta SET blob_sha = 'not-the-file'")
        .execute(db.pool())
        .await
        .expect("corrupt meta");
    assert_eq!(
        db.backfill_file_anchors().await.expect("backfill"),
        0,
        "the index does not describe the file"
    );

    index(&db, &repo, false).await;
    assert_eq!(db.backfill_file_anchors().await.expect("backfill"), 1);
}

#[tokio::test]
async fn backfill_reports_only_new_anchors() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "pub fn stable() -> u8 { 1 }\n");
    repo.commit("first");
    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "stable", "stable returns one.").await;
    legacy_anchor(&db, id, &repo, "src/lib.rs").await;

    assert_eq!(db.backfill_file_anchors().await.expect("backfill"), 1);
    // Recreate the eligible legacy row while keeping the symbol anchor.
    legacy_anchor(&db, id, &repo, "src/lib.rs").await;
    assert_eq!(
        db.backfill_file_anchors().await.expect("backfill"),
        1,
        "the equivalent body anchor absorbs the legacy row"
    );
    assert_eq!(db.memory_anchors(id).await.expect("anchors").len(), 0);
}

#[tokio::test]
async fn backfill_ignores_another_symbols_qualified_name() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "struct Alpha; impl Alpha { fn run() {} }\n");
    repo.commit("first");
    let db = db().await;
    index(&db, &repo, true).await;
    for text in ["Beta::run starts it", "Alpha::run::inner starts it"] {
        let id = memory(&db, "runner", text).await;
        legacy_anchor(&db, id, &repo, "src/lib.rs").await;
        assert_eq!(
            db.backfill_file_anchors().await.expect("backfill"),
            0,
            "{text}"
        );
    }
}

#[tokio::test]
async fn backfill_does_not_match_inside_a_dollar_identifier() {
    let repo = Repo::new();
    repo.write("src/a.js", "function foo() {}\n");
    repo.commit("first");
    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "cart", "reuse $foo for the cart").await;
    legacy_anchor(&db, id, &repo, "src/a.js").await;

    assert_eq!(db.backfill_file_anchors().await.expect("backfill"), 0);
}

#[tokio::test]
async fn backfill_accepts_a_prose_colon_after_the_name() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "pub fn stable() -> u8 { 1 }\n");
    repo.commit("first");
    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "Return value", "stable: returns one").await;
    legacy_anchor(&db, id, &repo, "src/lib.rs").await;

    assert_eq!(db.backfill_file_anchors().await.expect("backfill"), 1);
}

#[tokio::test]
async fn backfill_ignores_a_name_inside_a_unicode_identifier() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "pub fn foo() -> u8 { 1 }\n");
    repo.commit("first");
    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "Return value", "foo\u{203f}bar is unrelated").await;
    legacy_anchor(&db, id, &repo, "src/lib.rs").await;

    assert_eq!(db.backfill_file_anchors().await.expect("backfill"), 0);
}

#[tokio::test]
async fn backfill_ignores_a_filename_mention_and_accepts_a_dotted_qualified_name() {
    let repo = Repo::new();
    repo.write(
        "src/run.py",
        "class A:\n    def run(self):\n        return 1\n",
    );
    repo.commit("first");
    let db = db().await;
    index(&db, &repo, true).await;

    let path_only = memory(&db, "See src/run.py", "See src/run.py for details").await;
    legacy_anchor(&db, path_only, &repo, "src/run.py").await;
    assert_eq!(
        db.backfill_file_anchors().await.expect("backfill"),
        0,
        "a filename is not a symbol mention"
    );

    let dotted = memory(&db, "Call A.run", "Call A.run() at startup").await;
    legacy_anchor(&db, dotted, &repo, "src/run.py").await;
    assert_eq!(db.backfill_file_anchors().await.expect("backfill"), 1);
    assert_eq!(status(&db, dotted).await[0].qualified_name, "A::run");
}

#[tokio::test]
async fn backfill_does_not_treat_a_rust_method_call_as_a_module_path() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "mod service { pub fn run() {} }\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "call", "Call service.run() at startup").await;
    legacy_anchor(&db, id, &repo, "src/lib.rs").await;

    assert_eq!(
        db.backfill_file_anchors().await.expect("backfill"),
        0,
        "a value method is not the module function"
    );
    assert_eq!(db.memory_anchors(id).await.expect("anchors").len(), 1);
}

#[tokio::test]
async fn backfill_matches_a_generic_impl_by_its_plain_type() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "impl<T> Foo<T> { fn run(&self) {} }\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "runner", "Foo::run starts the job.").await;
    legacy_anchor(&db, id, &repo, "src/lib.rs").await;
    let moved = db.backfill_file_anchors().await.expect("backfill");
    assert_eq!(moved, 1);
    assert_eq!(
        support::status(&db, id).await[0].qualified_name,
        "Foo<T>::run"
    );
}

#[tokio::test]
async fn backfill_matches_a_rust_turbofish_call_without_losing_type_arguments() {
    let repo = Repo::new();
    repo.write(
        "src/lib.rs",
        "struct Foo<T>(T);\nimpl Foo<u8> { fn run(&self) {} }\n",
    );
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "runner", "Call Foo::<u8>::run() before reset()").await;
    legacy_anchor(&db, id, &repo, "src/lib.rs").await;
    assert_eq!(db.backfill_file_anchors().await.expect("backfill"), 1);
    assert_eq!(status(&db, id).await[0].qualified_name, "Foo<u8>::run");

    let wrong = memory(&db, "wrong runner", "Call Foo::<i32>::run() before reset()").await;
    legacy_anchor(&db, wrong, &repo, "src/lib.rs").await;
    assert_eq!(
        db.backfill_file_anchors().await.expect("backfill"),
        0,
        "different type arguments are not the same impl"
    );
}

#[tokio::test]
async fn backfill_keeps_an_explicit_save_attachment() {
    let repo = Repo::new();
    repo.write("src/a.rs", "pub fn foo() -> u8 { 1 }\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "foo", "foo returns one.").await;
    db.anchor_memory(id, repo.path(), &["src/a.rs".to_string()])
        .await
        .expect("explicit anchor");
    let moved = db.backfill_file_anchors().await.expect("backfill");
    assert_eq!(moved, 0);
    let anchors = db.memory_anchors(id).await.expect("anchors");
    assert_eq!(anchors[0].origin, "selected");
}

#[tokio::test]
async fn a_promoted_symbol_still_links_same_file_memories() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "pub fn run() {}\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let promoted = memory(&db, "runner", "run starts the job.").await;
    legacy_anchor(&db, promoted, &repo, "src/lib.rs").await;
    assert_eq!(db.backfill_file_anchors().await.expect("backfill"), 1);

    let neighbor = memory(&db, "neighbor", "another note about the same file.").await;
    db.anchor_memory(neighbor, repo.path(), &["src/lib.rs".to_string()])
        .await
        .expect("neighbor anchor");
    let linked: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM memory_links
         WHERE from_id = ?1 AND to_id = ?2 AND relation = 'related'",
    )
    .bind(neighbor)
    .bind(promoted)
    .fetch_one(db.pool())
    .await
    .expect("links");
    assert_eq!(linked, 1);
}

#[tokio::test]
async fn backfill_accepts_a_clean_crlf_checkout() {
    let repo = Repo::new();
    repo.write(".gitattributes", "*.rs text eol=crlf\n");
    repo.write("src/lib.rs", "pub fn run() {}\r\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "runner", "run starts the job.").await;
    legacy_anchor(&db, id, &repo, "src/lib.rs").await;
    assert_eq!(db.backfill_file_anchors().await.expect("backfill"), 1);
    assert_eq!(support::status(&db, id).await[0].qualified_name, "run");
}

#[tokio::test]
async fn call_references_separated_by_slashes_keep_the_file_anchor() {
    let repo = Repo::new();
    repo.write(
        "src/lib.rs",
        "pub fn read() {}\npub fn write() {}\npub fn reset() {}\n",
    );
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    for (index, text) in ["Call read()/reset().", "Call write()/reset()."]
        .into_iter()
        .enumerate()
    {
        let id = memory(&db, &format!("io {index}"), text).await;
        legacy_anchor(&db, id, &repo, "src/lib.rs").await;
    }
    assert_eq!(db.backfill_file_anchors().await.expect("backfill"), 0);
}

#[cfg(unix)]
#[tokio::test]
async fn backfill_rejects_a_mode_changed_file() {
    use std::os::unix::fs::PermissionsExt;

    let repo = Repo::new();
    repo.write("src/lib.rs", "pub fn run() {}\n");
    repo.commit("first");
    let mut permissions = std::fs::metadata(repo.path().join("src/lib.rs"))
        .expect("metadata")
        .permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(repo.path().join("src/lib.rs"), permissions).expect("chmod");
    let git = |args: &[&str]| {
        let mut command = std::process::Command::new("git");
        command.args(args).current_dir(repo.path());
        for var in saispace_core::git_history::REPO_ENV_VARS {
            command.env_remove(var);
        }
        let output = command.output().expect("git");
        assert!(output.status.success(), "git {args:?}");
        String::from_utf8_lossy(&output.stdout).to_string()
    };
    git(&["config", "core.filemode", "true"]);
    git(&["update-index", "--chmod=+x", "src/lib.rs"]);
    assert!(
        git(&["diff", "--cached", "--summary", "HEAD", "--", "src/lib.rs"]).contains("mode change"),
        "the fixture must expose a staged mode-only change"
    );

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "runner", "run starts the job.").await;
    legacy_anchor(&db, id, &repo, "src/lib.rs").await;
    assert_eq!(db.backfill_file_anchors().await.expect("backfill"), 0);
    assert_eq!(db.memory_anchors(id).await.expect("anchors").len(), 1);
}

#[tokio::test]
async fn backfill_skips_migrated_explicit_rows() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "pub fn run() {}\n");
    repo.commit("first");
    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "runner", "run starts the job.").await;
    legacy_anchor(&db, id, &repo, "src/lib.rs").await;
    // v0.2.0 rows were migrated with origin 'explicit'.
    sqlx::query("UPDATE memory_anchors SET origin = 'explicit' WHERE memory_id = ?1")
        .bind(id)
        .execute(db.pool())
        .await
        .expect("migrate origin");
    let origin: String =
        sqlx::query_scalar("SELECT origin FROM memory_anchors WHERE memory_id = ?1")
            .bind(id)
            .fetch_one(db.pool())
            .await
            .expect("origin");
    assert_eq!(origin, "explicit");
    assert_eq!(db.backfill_file_anchors().await.expect("backfill"), 0);
    assert_eq!(db.memory_anchors(id).await.expect("anchors").len(), 1);
}

#[tokio::test]
async fn backfill_ignores_a_bare_name_before_a_dotted_missing_member() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "pub struct Client;\n");
    repo.commit("first");
    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "client", "Client.missing() is not implemented.").await;
    legacy_anchor(&db, id, &repo, "src/lib.rs").await;
    assert_eq!(db.backfill_file_anchors().await.expect("backfill"), 0);
    assert_eq!(db.memory_anchors(id).await.expect("anchors").len(), 1);
}

#[tokio::test]
async fn backfill_skips_a_dirty_inferred_capture() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "pub fn run() {}\n");
    repo.commit("first");
    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "runner", "src/lib.rs has run.").await;
    repo.write("src/lib.rs", "pub fn run() { 2 }\n");
    db.anchor_memory(id, repo.path(), &[])
        .await
        .expect("anchor");
    assert_eq!(db.memory_anchors(id).await.expect("anchors").len(), 1);
    repo.write("src/lib.rs", "pub fn run() {}\n");
    assert_eq!(db.backfill_file_anchors().await.expect("backfill"), 0);
    assert_eq!(db.memory_anchors(id).await.expect("anchors").len(), 1);
}

#[tokio::test]
async fn backfill_counts_self_qualified_references() {
    let repo = Repo::new();
    repo.write(
        "src/lib.rs",
        "pub mod tool { pub fn run() {} }\npub fn reset() {}\n",
    );
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "tools", "Call self::tool::run() before reset()").await;
    legacy_anchor(&db, id, &repo, "src/lib.rs").await;

    assert_eq!(
        db.backfill_file_anchors().await.expect("backfill"),
        0,
        "both references must count, so the file anchor stays"
    );
    assert_eq!(db.memory_anchors(id).await.expect("anchors").len(), 1);
}

#[tokio::test]
async fn backfill_does_not_use_a_rust_crate_path_on_python() {
    let repo = Repo::new();
    repo.write(
        "client.py",
        "class Client:\n    def run(self):\n        pass\n\ndef reset():\n    pass\n",
    );
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "client", "Call crate::Client::run() before reset()").await;
    legacy_anchor(&db, id, &repo, "client.py").await;

    assert_eq!(
        db.backfill_file_anchors().await.expect("backfill"),
        0,
        "an unresolved Rust path keeps the file attachment"
    );
    assert_eq!(db.memory_anchors(id).await.expect("anchors").len(), 1);
}

#[tokio::test]
async fn backfill_keeps_the_file_for_a_field_after_a_turbofish() {
    let repo = Repo::new();
    repo.write(
        "src/lib.rs",
        "pub struct Pair<T>(T);\nimpl<T> Pair<T> { pub const LEN: usize = 0; }\n",
    );
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "len", "Use crate::Pair::<u8>::LEN at startup").await;
    legacy_anchor(&db, id, &repo, "src/lib.rs").await;
    assert_eq!(
        db.backfill_file_anchors().await.expect("backfill"),
        0,
        "a longer path after the generic arguments is another declaration"
    );
    assert_eq!(db.memory_anchors(id).await.expect("anchors").len(), 1);
}

#[tokio::test]
async fn backfill_does_not_match_a_rust_raw_spelling_on_python() {
    let repo = Repo::new();
    repo.write(
        "client.py",
        "class Client:\n    def run(self):\n        pass\n\ndef reset():\n    pass\n",
    );
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "client", "Call Client::r#run() before reset()").await;
    legacy_anchor(&db, id, &repo, "client.py").await;
    assert_eq!(
        db.backfill_file_anchors().await.expect("backfill"),
        0,
        "a Rust raw spelling cannot select a Python method"
    );
}

#[tokio::test]
async fn backfill_keeps_a_bodyless_declaration_as_a_file_anchor() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "pub trait Read { fn read(&self) -> u8; }\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "read", "Read::read returns one.").await;
    legacy_anchor(&db, id, &repo, "src/lib.rs").await;
    assert_eq!(
        db.backfill_file_anchors().await.expect("backfill"),
        0,
        "a bodyless declaration has no body hash to anchor"
    );
    assert_eq!(db.memory_anchors(id).await.expect("anchors").len(), 1);

    repo.write("src/lib.rs", "pub trait Read { fn read(&self) -> u16; }\n");
    index(&db, &repo, false).await;
    assert_eq!(
        db.anchor_states(&[id]).await.expect("states").get(&id),
        Some(&AnchorState::Stale)
    );
}

#[tokio::test]
async fn backfill_keeps_a_bodyless_go_function_as_a_file_anchor() {
    let repo = Repo::new();
    repo.write("run.go", "package main\n\nfunc run() int\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "run", "run is provided by assembly.").await;
    legacy_anchor(&db, id, &repo, "run.go").await;
    assert_eq!(
        db.backfill_file_anchors().await.expect("backfill"),
        0,
        "a Go declaration without a body has no body hash to anchor"
    );
    assert_eq!(db.memory_anchors(id).await.expect("anchors").len(), 1);
}

#[tokio::test]
async fn backfill_keeps_a_crlf_bodyless_declaration_as_a_file_anchor() {
    let repo = Repo::new();
    repo.write(
        "src/lib.rs",
        "pub trait Read {\r\n\r\n\r\n    fn read(&self) -> u8;\r\n}\r\n",
    );
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "read", "Read::read returns one.").await;
    legacy_anchor(&db, id, &repo, "src/lib.rs").await;
    assert_eq!(
        db.backfill_file_anchors().await.expect("backfill"),
        0,
        "CRLF must not turn a bodyless declaration into a body anchor"
    );
    assert_eq!(db.memory_anchors(id).await.expect("anchors").len(), 1);
}

#[tokio::test]
async fn backfill_counts_a_bare_turbofish_call() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "pub fn run<T>() {}\npub fn reset() {}\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "Startup order", "Call run::<u8>() before reset()").await;
    legacy_anchor(&db, id, &repo, "src/lib.rs").await;
    assert_eq!(
        db.backfill_file_anchors().await.expect("backfill"),
        0,
        "both the turbofish call and reset count"
    );
}

#[tokio::test]
async fn backfill_keeps_the_file_for_a_spaced_longer_path() {
    let repo = Repo::new();
    repo.write(
        "src/lib.rs",
        "pub struct Pair<T>(T);\nimpl<T> Pair<T> { pub const LEN: usize = 0; }\n",
    );
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "len", "Use crate::Pair :: LEN at startup").await;
    legacy_anchor(&db, id, &repo, "src/lib.rs").await;
    assert_eq!(
        db.backfill_file_anchors().await.expect("backfill"),
        0,
        "a longer path after the type keeps the file attachment"
    );
}

#[tokio::test]
async fn backfill_keeps_the_file_for_super_references() {
    let repo = Repo::new();
    repo.write(
        "src/lib.rs",
        "pub mod tool { pub fn run() {} pub mod child { pub fn reset() {} } }\n",
    );
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "Startup order", "Call super::run() before reset()").await;
    legacy_anchor(&db, id, &repo, "src/lib.rs").await;
    assert_eq!(
        db.backfill_file_anchors().await.expect("backfill"),
        0,
        "an unresolved parent-module path keeps the file attachment"
    );
}

#[tokio::test]
async fn a_promoted_symbol_removal_keeps_the_check_explanation() {
    let repo = Repo::new();
    repo.write("src/lib.rs", "pub fn run() {}\n");
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(&db, "runner", "run starts the job.").await;
    legacy_anchor(&db, id, &repo, "src/lib.rs").await;
    assert_eq!(db.backfill_file_anchors().await.expect("backfill"), 1);

    repo.write("src/lib.rs", "pub fn other() {}\n");
    index(&db, &repo, false).await;
    assert_eq!(
        db.memory_for_file(repo.path(), "src/lib.rs")
            .await
            .expect("explanation"),
        Some("runner".to_string()),
        "the promoted memory still explains its file after the symbol is gone"
    );
}

#[tokio::test]
async fn backfill_counts_a_qualified_turbofish_call() {
    let repo = Repo::new();
    repo.write(
        "src/lib.rs",
        "pub mod tools { pub fn run<T>() {} }\npub fn reset() {}\n",
    );
    repo.commit("first");

    let db = db().await;
    index(&db, &repo, true).await;
    let id = memory(
        &db,
        "Startup order",
        "Call tools::run::<u8>() before reset()",
    )
    .await;
    legacy_anchor(&db, id, &repo, "src/lib.rs").await;
    assert_eq!(
        db.backfill_file_anchors().await.expect("backfill"),
        0,
        "a qualified turbofish names an existing function"
    );
}
