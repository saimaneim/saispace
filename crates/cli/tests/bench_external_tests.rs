use std::fs;
use std::path::PathBuf;
use std::process::Command;

/// Tiny LongMemEval-S-shaped file with known retrieval outcomes:
/// item 1 hits and recalls everything, item 2 hits one of two answers,
/// item 3 misses, and item 4 has no answers so it is skipped.
const FIXTURE: &str = r#"[
  {
    "question_id": "q1",
    "question": "alpha database migration",
    "answer_session_ids": ["s1"],
    "haystack_session_ids": ["s1", "s2"],
    "haystack_sessions": [
      [
        {"role": "user", "content": "how did the alpha database migration go"},
        {"role": "assistant", "content": "the alpha database migration was rolled back in production"}
      ],
      [
        {"role": "user", "content": "pasta recipe for tonight"},
        {"role": "assistant", "content": "boil the pasta for ten minutes"}
      ]
    ]
  },
  {
    "question_id": "q2",
    "question": "beta deploy region",
    "answer_session_ids": ["c", "d"],
    "haystack_session_ids": ["c", "d", "f1", "f2", "f3", "f4", "f5"],
    "haystack_sessions": [
      [
        {"role": "user", "content": "beta deploy region beta deploy region beta deploy region"},
        {"role": "assistant", "content": "beta deploy region beta deploy region"}
      ],
      [
        {"role": "user", "content": "garden watering schedule"},
        {"role": "assistant", "content": "water the plants at dawn"}
      ],
      [{"role": "user", "content": "beta deploy region note one"}],
      [{"role": "user", "content": "beta deploy region note two"}],
      [{"role": "user", "content": "beta deploy region note three"}],
      [{"role": "user", "content": "beta deploy region note four"}],
      [{"role": "user", "content": "beta deploy region note five"}]
    ]
  },
  {
    "question_id": "q3",
    "question": "gamma",
    "answer_session_ids": ["g7"],
    "haystack_session_ids": ["g1", "g2", "g3", "g4", "g5", "g6", "g7"],
    "haystack_sessions": [
      [{"role": "user", "content": "gamma incident number one"}],
      [{"role": "user", "content": "gamma incident number two"}],
      [{"role": "user", "content": "gamma incident number three"}],
      [{"role": "user", "content": "gamma incident number four"}],
      [{"role": "user", "content": "gamma incident number five"}],
      [{"role": "user", "content": "gamma incident number six"}],
      [{"role": "user", "content": "delta unrelated content"}]
    ]
  },
  {
    "question_id": "q4",
    "question": "unanswered question",
    "haystack_session_ids": ["u1"],
    "haystack_sessions": [[{"role": "user", "content": "nothing to answer here"}]]
  }
]"#;

struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let n = format!(
            "{nanos}-{}",
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        let root = std::env::temp_dir().join(format!("sai-bench-external-{n}"));
        fs::create_dir_all(root.join(".git")).expect("mkdir git");
        fs::write(root.join(".git").join("HEAD"), "ref: refs/heads/main\n").expect("git head");
        fs::write(root.join("longmemeval.json"), FIXTURE).expect("write fixture");
        Self { root }
    }

    fn sai(&self, args: &[&str]) -> std::process::Output {
        let fake_db = self.root.join("never-created/saispace.db");
        Command::new(env!("CARGO_BIN_EXE_sai"))
            .args(args)
            .current_dir(&self.root)
            .env("SAISPACE_DB_PATH", &fake_db)
            .output()
            .expect("run sai")
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-9,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn external_longmemeval_json_reports_hit_recall_and_latency() {
    let sb = Sandbox::new();
    let out = sb.sai(&[
        "bench",
        "--external-longmemeval",
        "longmemeval.json",
        "--json",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid json");

    assert_eq!(report["file"], "longmemeval.json");
    assert_eq!(report["questions"], 3);
    assert_eq!(report["skipped"], 1);
    assert_eq!(report["top_k"], 5);
    close(report["any_hit_at_5"].as_f64().expect("any-hit"), 2.0 / 3.0);
    close(
        report["recall_all_at_5"].as_f64().expect("recall-all"),
        1.0 / 3.0,
    );
    assert!(
        report["latency_ms_p50"].as_f64().expect("p50") >= 0.0,
        "p50 must be a number"
    );
    assert!(
        report["latency_ms_p95"].as_f64().expect("p95")
            >= report["latency_ms_p50"].as_f64().expect("p50"),
        "p95 must not be below p50"
    );

    // The external run records nothing and never touches the real database.
    assert!(!sb.root.join("bench/history.jsonl").exists());
    assert!(!sb.root.join("never-created").exists());
}

#[test]
fn external_longmemeval_table_output_is_human_readable() {
    let sb = Sandbox::new();
    let out = sb.sai(&["bench", "--external-longmemeval", "longmemeval.json"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    for needle in [
        "LongMemEval-S retrieval",
        "longmemeval.json",
        "any-hit@5",
        "recall-all@5",
        "latency p50",
        "latency p95",
        "3 questions evaluated, 1 skipped",
    ] {
        assert!(stdout.contains(needle), "missing '{needle}' in:\n{stdout}");
    }
}
