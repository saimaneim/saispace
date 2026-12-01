//! `import_claude_code` against a minimal Claude Code transcript tree.

use saispace_core::db::import_claude_code::ClaudeCodeImportOptions;
use saispace_core::{Db, MemoryKind, MemoryScope};
use std::path::{Path, PathBuf};

const TRANSCRIPT: &str = r#"{"type":"summary","summary":"Fix the flaky importer test","leafUuid":"leaf-1"}
{"type":"user","uuid":"u1","timestamp":"2026-11-24T10:00:00.000Z","cwd":"/nonexistent/work/alpha","gitBranch":"main","message":{"role":"user","content":"Add an importer for transcripts"}}
{"type":"assistant","uuid":"a1","timestamp":"2026-11-24T10:00:05.000Z","cwd":"/nonexistent/work/alpha","message":{"role":"assistant","content":[{"type":"text","text":"I will use npm to install the parser."},{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"npm install parser"}}]}}
{"type":"user","uuid":"u2","timestamp":"2026-11-24T10:00:06.000Z","cwd":"/nonexistent/work/alpha","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","is_error":true,"content":"npm ERR! missing script: parser-build\nexport API_TOKEN=sk-proj-abcdefghijklmnopqrstuvwxyz"}]}}
{"type":"assistant","uuid":"a2","timestamp":"2026-11-24T10:00:10.000Z","cwd":"/nonexistent/work/alpha","message":{"role":"assistant","content":[{"type":"tool_use","id":"t2","name":"Bash","input":{"command":"npm run build"}}]}}
{"type":"user","uuid":"u3","timestamp":"2026-11-24T10:00:12.000Z","cwd":"/nonexistent/work/alpha","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t2","content":"built in 2s"}]}}
{"type":"user","uuid":"u4","timestamp":"2026-11-24T10:01:00.000Z","cwd":"/nonexistent/work/alpha","message":{"role":"user","content":"No uses npm, siempre usa bun en este proyecto"}}
{"type":"user","uuid":"u5","timestamp":"2026-11-24T10:02:00.000Z","cwd":"/nonexistent/work/alpha","isSidechain":true,"message":{"role":"user","content":"No uses npm, siempre usa bun en el subagente"}}
{"type":"user","uuid":"u6","timestamp":"2026-11-24T10:03:00.000Z","cwd":"/nonexistent/work/alpha","isCompactSummary":true,"message":{"role":"user","content":"This session is being continued. The importer now reads JSONL transcripts."}}
not json at all
"#;

fn write_transcripts(dir: &Path) -> PathBuf {
    let root = dir.join("projects");
    let session_dir = root.join("-nonexistent-work-alpha");
    std::fs::create_dir_all(&session_dir).expect("mkdir");
    std::fs::write(session_dir.join("s-1.jsonl"), TRANSCRIPT).expect("write transcript");
    root
}

#[tokio::test]
async fn imports_corrections_errors_and_summaries_once() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = write_transcripts(dir.path());
    let before = std::fs::read(root.join("-nonexistent-work-alpha/s-1.jsonl")).expect("read");
    let db = Db::open(&dir.path().join("s.db")).await.expect("db");

    let dry = db
        .import_claude_code(
            &root,
            &ClaudeCodeImportOptions {
                dry_run: true,
                ..ClaudeCodeImportOptions::default()
            },
        )
        .await
        .expect("dry run");
    assert_eq!(dry.imported, 4, "{dry:?}");
    assert!(
        db.recent_memories(MemoryScope::All, 50)
            .await
            .expect("list")
            .is_empty(),
        "a dry run writes nothing"
    );

    let report = db
        .import_claude_code(&root, &ClaudeCodeImportOptions::default())
        .await
        .expect("import");
    assert_eq!(report.imported, 4, "{report:?}");
    assert!(report.redacted >= 1, "{report:?}");

    let memories = db
        .recent_memories(MemoryScope::All, 50)
        .await
        .expect("memories");
    assert!(
        memories
            .iter()
            .all(|m| m.project_name.as_deref() == Some("alpha"))
    );
    let by_kind = |kind| memories.iter().filter(|m| m.kind == kind).count();
    assert_eq!(by_kind(MemoryKind::Preference), 1, "sidechain is ignored");
    assert_eq!(by_kind(MemoryKind::Bugfix), 1);
    assert_eq!(by_kind(MemoryKind::SessionSummary), 2);

    let fix = memories
        .iter()
        .find(|m| m.kind == MemoryKind::Bugfix)
        .expect("bugfix");
    assert!(fix.content.contains("npm run build"), "{}", fix.content);
    assert!(!fix.content.contains("sk-proj"), "{}", fix.content);
    let triggers = db.memory_triggers(fix.id).await.expect("triggers");
    assert_eq!(triggers.len(), 1, "{triggers:?}");

    let again = db
        .import_claude_code(&root, &ClaudeCodeImportOptions::default())
        .await
        .expect("second import");
    assert_eq!(again.imported, 0, "{again:?}");
    assert_eq!(again.omitted, 4, "{again:?}");

    let other = db
        .import_claude_code(
            &root,
            &ClaudeCodeImportOptions {
                project: Some("beta".into()),
                dry_run: true,
            },
        )
        .await
        .expect("filtered");
    assert_eq!(other.read, 0, "{other:?}");
    assert_eq!(
        std::fs::read(root.join("-nonexistent-work-alpha/s-1.jsonl")).expect("read"),
        before,
        "transcripts are never written"
    );
}

#[tokio::test]
async fn missing_directory_is_an_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("s.db")).await.expect("db");
    let err = db
        .import_claude_code(
            &dir.path().join("nope"),
            &ClaudeCodeImportOptions::default(),
        )
        .await
        .expect_err("missing dir");
    assert!(err.to_string().contains("not found"), "{err}");
}

#[tokio::test]
async fn caveats_do_not_hide_corrections_and_repeated_failures_settle_together() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("projects/p");
    std::fs::create_dir_all(&root).expect("mkdir");
    let transcript = [
        r#"{"type":"user","timestamp":"2026-11-24T10:00:00.000Z","cwd":"/nonexistent/work/beta","message":{"role":"user","content":[{"type":"text","text":"Caveat: messages below were generated by the user while running local commands."},{"type":"text","text":"Nunca uses unwrap, siempre devuelve el error"}]}}"#,
        r#"{"type":"assistant","timestamp":"2026-11-24T10:00:05.000Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"cargo test"}}]}}"#,
        r#"{"type":"user","timestamp":"2026-11-24T10:00:06.000Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","is_error":true,"content":"error[E0425]: cannot find value `total` in this scope"}]}}"#,
        r#"{"type":"assistant","timestamp":"2026-11-24T10:00:07.000Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"t2","name":"Bash","input":{"command":"cargo test"}}]}}"#,
        r#"{"type":"user","timestamp":"2026-11-24T10:00:08.000Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t2","is_error":true,"content":"error[E0425]: cannot find value `total` in this scope"}]}}"#,
        r#"{"type":"assistant","timestamp":"2026-11-24T10:00:09.000Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"t3","name":"Bash","input":{"command":"cargo test"}}]}}"#,
        r#"{"type":"user","timestamp":"2026-11-24T10:00:10.000Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t3","content":"ok"}]}}"#,
        r#"{"type":"assistant","timestamp":"2026-11-24T10:00:11.000Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"t4","name":"Bash","input":{"command":"cargo build"}}]}}"#,
        r#"{"type":"user","timestamp":"2026-11-24T10:00:12.000Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t4","content":"ok"}]}}"#,
    ]
    .join("\n");
    std::fs::write(root.join("s.jsonl"), transcript).expect("write");
    let db = Db::open(&dir.path().join("s.db")).await.expect("db");

    let report = db
        .import_claude_code(
            &dir.path().join("projects"),
            &ClaudeCodeImportOptions::default(),
        )
        .await
        .expect("import");
    assert_eq!(
        report.imported, 2,
        "one correction and one fixed error: {report:?}"
    );
}

fn write_session(dir: &Path, lines: &[&str]) -> PathBuf {
    let root = dir.join("projects");
    std::fs::create_dir_all(root.join("p")).expect("mkdir");
    std::fs::write(root.join("p/s.jsonl"), lines.join("\n")).expect("write");
    root
}

#[tokio::test]
async fn a_success_on_another_resource_does_not_resolve_a_failure() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = write_session(
        dir.path(),
        &[
            r#"{"type":"user","cwd":"/nonexistent/work/gamma","timestamp":"2026-11-24T10:00:00.000Z","message":{"role":"user","content":"hello there"}}"#,
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"/missing.txt"}}]}}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","is_error":true,"content":"File does not exist: /missing.txt"}]}}"#,
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"t2","name":"Read","input":{"file_path":"/other.txt"}}]}}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t2","content":"contents"}]}}"#,
        ],
    );
    let db = Db::open(&dir.path().join("s.db")).await.expect("db");
    let report = db
        .import_claude_code(&root, &ClaudeCodeImportOptions::default())
        .await
        .expect("import");
    assert_eq!(report.imported, 0, "{report:?}");
}

#[tokio::test]
async fn credentials_never_become_triggers() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = write_session(
        dir.path(),
        &[
            r#"{"type":"user","cwd":"/nonexistent/work/delta","timestamp":"2026-11-24T10:00:00.000Z","message":{"role":"user","content":"hello there"}}"#,
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"login run"}}]}}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","is_error":true,"content":"login failed API_TOKEN=hunter2secretvalue for service"}]}}"#,
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"t2","name":"Bash","input":{"command":"login retry"}}]}}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t2","content":"ok"}]}}"#,
        ],
    );
    let db = Db::open(&dir.path().join("s.db")).await.expect("db");
    db.import_claude_code(&root, &ClaudeCodeImportOptions::default())
        .await
        .expect("import");
    let memories = db
        .recent_memories(MemoryScope::All, 10)
        .await
        .expect("memories");
    let fix = memories
        .iter()
        .find(|m| m.kind == MemoryKind::Bugfix)
        .expect("bugfix");
    assert!(!fix.content.contains("hunter2"), "{}", fix.content);
    let triggers = db.memory_triggers(fix.id).await.expect("triggers");
    assert_eq!(triggers.len(), 0, "{triggers:?}");
}

#[tokio::test]
async fn reimport_keeps_triggers_edited_by_hand() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = write_session(
        dir.path(),
        &[
            r#"{"type":"user","cwd":"/nonexistent/work/epsilon","timestamp":"2026-11-24T10:00:00.000Z","message":{"role":"user","content":"hello there"}}"#,
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"deploy now"}}]}}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","is_error":true,"content":"deploy refused: stale lockfile detected"}]}}"#,
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"t2","name":"Bash","input":{"command":"deploy again"}}]}}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t2","content":"ok"}]}}"#,
        ],
    );
    let db = Db::open(&dir.path().join("s.db")).await.expect("db");
    let options = ClaudeCodeImportOptions::default();
    db.import_claude_code(&root, &options).await.expect("first");
    let memories = db
        .recent_memories(MemoryScope::All, 10)
        .await
        .expect("memories");
    let fix = memories
        .iter()
        .find(|m| m.kind == MemoryKind::Bugfix)
        .expect("bugfix");
    db.set_memory_triggers(fix.id, &["lockfile mismatch detected"])
        .await
        .expect("edit triggers");

    db.import_claude_code(&root, &options).await.expect("again");
    let triggers = db.memory_triggers(fix.id).await.expect("triggers");
    assert_eq!(triggers, ["lockfile mismatch detected"]);
}
