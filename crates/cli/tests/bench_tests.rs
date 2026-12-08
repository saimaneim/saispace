use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

struct BenchSandbox {
    root: PathBuf,
}

impl BenchSandbox {
    fn new(tag: &str) -> Self {
        // Clocks may tick coarser than a test run (macOS): a counter keeps
        // parallel tests from sharing, and deleting, one directory.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let n = format!(
            "{nanos}-{}",
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        let root = std::env::temp_dir().join(format!("sai-bench-{tag}-{n}"));
        fs::create_dir_all(root.join(".git")).expect("mkdir git");
        fs::write(root.join(".git").join("HEAD"), "ref: refs/heads/main\n").expect("git head");
        Self { root }
    }

    fn copy_fixtures_from_repo(&self) -> PathBuf {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/fixtures");
        let dst = self.root.join("bench/fixtures");
        copy_dir_all(&src, &dst);
        dst
    }

    fn sai(&self, args: &[&str]) -> std::process::Output {
        let fake_db = self.root.join("never-created/saispace.db");
        Command::new(env!("CARGO_BIN_EXE_sai"))
            .args(args)
            .current_dir(&self.root)
            .env("SAISPACE_DB_PATH", &fake_db)
            .env("SAISPACE_BENCH_SCALE", "50")
            .output()
            .expect("run sai")
    }
}

impl Drop for BenchSandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn copy_dir_all(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).expect("mkdir dst");
    for entry in fs::read_dir(src).expect("read_dir") {
        let entry = entry.expect("entry");
        let ty = entry.file_type().expect("file_type");
        let target = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_all(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).expect("copy");
        }
    }
}

#[test]
fn cli_bench_json_record_and_compare_without_touching_real_db() {
    let sb = BenchSandbox::new("e2e");
    let _fixtures = sb.copy_fixtures_from_repo();

    let json_out = sb.sai(&["bench", "--json", "--record"]);
    assert!(
        json_out.status.success(),
        "{}",
        String::from_utf8_lossy(&json_out.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&json_out.stdout).expect("valid json");
    assert_eq!(report["version"], 1);
    assert!(report["git_sha"].is_string());
    assert!(report["date"].is_string());
    let metrics = report["metrics"].as_object().expect("metrics object");
    for key in [
        "correction_precision",
        "correction_recall",
        "correction_f1",
        "stop_accuracy",
        "search_recall_at_5",
        "search_mrr",
        "search_precision_at_1",
        "dupes_precision",
        "dupes_recall",
        "secret_scrub_precision",
        "secret_scrub_recall",
        "index_bytes",
        "index_tokens_est",
        "latency_context_ms_p50",
        "latency_search_ms_p50",
        "latency_save_ms_p50",
    ] {
        let m = &metrics[key];
        assert!(m["value"].is_number(), "missing value for {key}");
        assert!(m["unit"].is_string(), "missing unit for {key}");
        assert!(
            m["higher_is_better"].is_boolean(),
            "missing higher_is_better for {key}"
        );
        assert!(
            m["informational"].is_boolean(),
            "missing informational for {key}"
        );
    }

    let compare_ok = sb.sai(&["bench", "--compare"]);
    assert_eq!(
        compare_ok.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&compare_ok.stdout)
    );
    assert!(sb.root.join("bench/history.jsonl").is_file());
    assert!(!sb.root.join("never-created").exists());
}

const LOCOMO_FIXTURE: &str = r#"[
  {
    "sample_id": "conv-1",
    "conversation": {
      "session_1": {
        "1": {"speaker": "Ana", "dia_id": "D1:1", "text": "I booked the flight to Lisbon in May."},
        "2": {"speaker": "Beto", "dia_id": "D1:2", "text": "The hotel is near the river."}
      }
    },
    "qa": [
      {"question": "I booked the flight to Lisbon", "evidence": ["D1:1"], "category": 4},
      {"question": "What is the capital of Portugal?", "evidence": [], "category": 3},
      {"question": "What did Ana say about the car?", "evidence": ["D9:1"], "category": 5}
    ]
  }
]"#;

const LONGMEMEVAL_M_FIXTURE: &str = r#"[
  {
    "question": "Where is the deploy configuration kept?",
    "answer_session_ids": ["s2"],
    "haystack_session_ids": ["s1", "s2"],
    "haystack_sessions": [
      [{"role": "user", "content": "The garden needs water."}],
      [{"role": "user", "content": "The deploy configuration lives in the ops repository."}]
    ]
  }
]"#;

#[test]
fn locomo_reports_any_hit_and_splits_categories() {
    let sb = BenchSandbox::new("locomo");
    let fixture = sb.root.join("locomo.json");
    fs::write(&fixture, LOCOMO_FIXTURE).expect("write");
    let out = sb.sai(&[
        "bench",
        "--dataset",
        "locomo",
        "--input",
        fixture.to_str().expect("path"),
        "--json",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(report["dataset"], "locomo");
    assert_eq!(report["questions"], 1);
    assert_eq!(report["skipped"], 1, "the question without evidence");
    assert_eq!(report["any_hit_at_5"].as_f64().expect("any-hit"), 1.0);
    let categories = report["categories"].as_array().expect("categories");
    assert_eq!(categories.len(), 1);
    assert_eq!(categories[0]["category"], "single-hop");
    assert_eq!(categories[0]["questions"], 1);
    assert_eq!(report["adversarial"]["questions"], 1);
}

#[test]
fn locomo_prints_a_table_without_json() {
    let sb = BenchSandbox::new("locomo-table");
    let fixture = sb.root.join("locomo.json");
    fs::write(&fixture, LOCOMO_FIXTURE).expect("write");
    let out = sb.sai(&[
        "bench",
        "--dataset",
        "locomo",
        "--input",
        fixture.to_str().expect("path"),
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("LoCoMo retrieval"), "{text}");
    assert!(text.contains("single-hop"), "{text}");
    assert!(text.contains("adversarial"), "{text}");
    assert!(text.contains("any-hit@10"), "{text}");
    assert!(text.contains("recall-all@10"), "{text}");
}

#[test]
fn longmemeval_m_reports_mean_latency_and_database_size() {
    let sb = BenchSandbox::new("longmemeval-m");
    let fixture = sb.root.join("longmemeval_m.json");
    fs::write(&fixture, LONGMEMEVAL_M_FIXTURE).expect("write");
    let out = sb.sai(&[
        "bench",
        "--dataset",
        "longmemeval-m",
        "--input",
        fixture.to_str().expect("path"),
        "--json",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(report["dataset"], "longmemeval-m");
    assert_eq!(report["questions"], 1);
    assert_eq!(report["any_hit_at_5"].as_f64().expect("any-hit"), 1.0);
    assert!(report["latency_ms_mean"].as_f64().expect("mean") >= 0.0);
    assert!(
        report["database_bytes"].as_u64().expect("bytes") > 0,
        "the indexed haystack has a size"
    );
}

#[test]
fn dataset_and_input_must_come_together() {
    let sb = BenchSandbox::new("dataset-flags");
    let missing_input = sb.sai(&["bench", "--dataset", "locomo"]);
    assert!(!missing_input.status.success());
    assert!(
        String::from_utf8_lossy(&missing_input.stderr).contains("--input"),
        "{}",
        String::from_utf8_lossy(&missing_input.stderr)
    );
    let missing_dataset = sb.sai(&["bench", "--input", "locomo.json"]);
    assert!(!missing_dataset.status.success());
    assert!(
        String::from_utf8_lossy(&missing_dataset.stderr).contains("--dataset"),
        "{}",
        String::from_utf8_lossy(&missing_dataset.stderr)
    );
    let unknown = sb.sai(&["bench", "--dataset", "squad", "--input", "x.json"]);
    assert!(!unknown.status.success());
    let message = String::from_utf8_lossy(&unknown.stderr).into_owned();
    assert!(message.contains("longmemeval-m"), "{message}");
}

#[test]
fn limit_keeps_the_run_short() {
    let sb = BenchSandbox::new("dataset-limit");
    let fixture = sb.root.join("locomo.json");
    fs::write(&fixture, LOCOMO_FIXTURE).expect("write");
    let out = sb.sai(&[
        "bench",
        "--dataset",
        "locomo",
        "--input",
        fixture.to_str().expect("path"),
        "--limit",
        "1",
        "--json",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(report["conversations"], 1);
}
