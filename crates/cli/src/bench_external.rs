//! Opt-in retrieval benchmarks on local datasets.
//!
//! `sai bench --dataset longmemeval-s|longmemeval-m --input <json>` reuses the
//! bench database setup, search and latency helpers, and runs in isolated
//! databases: it never touches the real `saispace.db`, the fixtures or
//! `bench/history.jsonl`. `locomo` lives next door in `bench_locomo`.

use crate::{CliError, CliResult};
use saispace_core::models::{MemoryKind, SaveMemoryInput, SearchKind};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use super::{count_to_f64, median_ms, setup_bench_db};

const TOP_K: usize = 5;
const PROJECT_NAME: &str = "longmemeval";
const PROJECT_PATH: &str = "/bench/longmemeval";
/// Below the memory content cap: longer sessions are stored in pieces.
const CHUNK_CHARS: usize = 15_000;
/// Enough hits that a session split in pieces still fills the top 5.
const SEARCH_LIMIT: i64 = 50;

/// The datasets `--dataset` accepts.
pub const DATASET_NAMES: &str = "longmemeval-s, longmemeval-m, locomo";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dataset {
    LongMemEvalS,
    LongMemEvalM,
    Locomo,
}

impl Dataset {
    /// Parses the `--dataset` value, accepting underscores and the bare
    /// `longmemeval` alias for the small set.
    ///
    /// # Errors
    ///
    /// Returns the list of valid names when the value is unknown.
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "longmemeval" | "longmemeval-s" => Ok(Self::LongMemEvalS),
            "longmemeval-m" => Ok(Self::LongMemEvalM),
            "locomo" => Ok(Self::Locomo),
            other => Err(format!(
                "unknown dataset '{other}': expected one of {DATASET_NAMES}"
            )),
        }
    }

    /// Human-readable name for the table header.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::LongMemEvalS => "LongMemEval-S",
            Self::LongMemEvalM => "LongMemEval-M",
            Self::Locomo => "LoCoMo",
        }
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::LongMemEvalS => "longmemeval-s",
            Self::LongMemEvalM => "longmemeval-m",
            Self::Locomo => "locomo",
        }
    }
}

/// Dispatches an external dataset run: no recording, no comparison.
pub fn run(dataset: Dataset, path: &Path, json: bool, limit: Option<usize>) -> CliResult<ExitCode> {
    match dataset {
        Dataset::LongMemEvalS => run_longmemeval(Dataset::LongMemEvalS, path, json, limit),
        Dataset::LongMemEvalM => run_longmemeval(Dataset::LongMemEvalM, path, json, limit),
        Dataset::Locomo => super::bench_locomo::run(path, json, limit),
    }
}

/// Missing and `null` both fall back to the type default, so partial items
/// from hand-trimmed datasets still load.
fn null_or_missing_is_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Deserialize)]
struct Turn {
    #[serde(default, deserialize_with = "null_or_missing_is_default")]
    role: String,
    #[serde(default, deserialize_with = "null_or_missing_is_default")]
    content: String,
}

#[derive(Debug, Deserialize)]
struct LongMemEvalItem {
    question: String,
    #[serde(default, deserialize_with = "null_or_missing_is_default")]
    answer_session_ids: Vec<String>,
    #[serde(default, deserialize_with = "null_or_missing_is_default")]
    haystack_session_ids: Vec<String>,
    #[serde(default, deserialize_with = "null_or_missing_is_default")]
    haystack_sessions: Vec<Vec<Turn>>,
}

impl LongMemEvalItem {
    /// One `(session id, text)` pair per haystack session, with a synthetic id
    /// when the parallel id list is missing or shorter than the sessions.
    fn haystack(&self) -> impl Iterator<Item = (String, String)> + '_ {
        self.haystack_sessions
            .iter()
            .enumerate()
            .map(|(idx, turns)| {
                let id = self
                    .haystack_session_ids
                    .get(idx)
                    .map(|id| id.trim().to_string())
                    .filter(|id| !id.is_empty())
                    .unwrap_or_else(|| format!("session_{idx}"));
                (id, render_session(turns))
            })
    }

    /// Answer ids, ignoring blank entries.
    fn answers(&self) -> HashSet<&str> {
        self.answer_session_ids
            .iter()
            .map(|id| id.trim())
            .filter(|id| !id.is_empty())
            .collect()
    }
}

/// `text` in pieces of at most [`CHUNK_CHARS`] characters, split at line ends
/// when possible. Blank text gives no pieces.
fn chunks(text: &str) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut current = String::new();
    for line in text.lines() {
        let mut line = line;
        while line.chars().count() > CHUNK_CHARS {
            let cut = line
                .char_indices()
                .nth(CHUNK_CHARS)
                .map_or(line.len(), |(i, _)| i);
            if !current.is_empty() {
                pieces.push(std::mem::take(&mut current));
            }
            pieces.push(line[..cut].to_string());
            line = &line[cut..];
        }
        if current.chars().count() + line.chars().count() + 1 > CHUNK_CHARS {
            pieces.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push('\n');
        }
        current.push_str(line);
    }
    pieces.push(current);
    pieces.retain(|piece| !piece.trim().is_empty());
    pieces
}

fn render_session(turns: &[Turn]) -> String {
    turns
        .iter()
        .map(|turn| {
            if turn.role.is_empty() {
                turn.content.clone()
            } else {
                format!("{}: {}", turn.role, turn.content)
            }
        })
        .collect::<Vec<String>>()
        .join("\n")
}

#[derive(Debug, Serialize)]
pub struct LongMemEvalReport {
    pub dataset: &'static str,
    /// File name only, never the full path.
    pub file: String,
    pub questions: usize,
    pub skipped: usize,
    pub top_k: usize,
    pub any_hit_at_5: f64,
    pub recall_all_at_5: f64,
    pub latency_ms_p50: f64,
    pub latency_ms_p95: f64,
    /// LongMemEval-M only: indexing time per question, and the file size a
    /// ~500-session haystack leaves behind.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latency_ms_mean: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ingest_ms_p50: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub database_bytes: Option<u64>,
}

#[derive(Default)]
struct Totals {
    evaluated: usize,
    skipped: usize,
    any_hit: usize,
    recall_all: usize,
    latencies: Vec<f64>,
    ingest: Vec<f64>,
    database_bytes: Option<u64>,
}

/// Seeds a repository for one question with one batched transaction and maps
/// every stored memory back to the session it came from.
async fn ingest(
    db: &saispace_core::Db,
    item: &LongMemEvalItem,
    project_id: uuid::Uuid,
) -> CliResult<HashMap<uuid::Uuid, String>> {
    let mut inputs = Vec::new();
    let mut sessions = Vec::new();
    for (session_id, text) in item.haystack() {
        for content in chunks(&text) {
            inputs.push(SaveMemoryInput {
                project_id: Some(project_id),
                project_name: None,
                kind: MemoryKind::Note,
                title: session_id.clone(),
                content,
                topic_key: None,
            });
            sessions.push(session_id.clone());
        }
    }
    let saved = db.save_memories_batch(inputs).await?;
    Ok(saved.into_iter().map(|m| m.id).zip(sessions).collect())
}

async fn score_question(
    db: &saispace_core::Db,
    item: &LongMemEvalItem,
    project_id: uuid::Uuid,
    id_to_session: &HashMap<uuid::Uuid, String>,
) -> CliResult<(bool, bool, f64)> {
    let start = Instant::now();
    let hits = match db
        .search(&item.question, Some(project_id), Some(SEARCH_LIMIT))
        .await
    {
        Ok(hits) => hits,
        Err(saispace_core::CoreError::Validation(_)) => Vec::new(),
        Err(err) => return Err(err.into()),
    };
    let latency_ms = start.elapsed().as_secs_f64() * 1000.0;

    let mut top: Vec<String> = Vec::new();
    for session in hits
        .into_iter()
        .filter(|hit| hit.kind == SearchKind::Memory)
        .filter_map(|hit| id_to_session.get(&hit.id).cloned())
    {
        if !top.contains(&session) {
            top.push(session);
        }
        if top.len() == TOP_K {
            break;
        }
    }

    let answers = item.answers();
    let any_hit = top.iter().any(|session| answers.contains(session.as_str()));
    let recall_all = answers
        .iter()
        .all(|answer| top.iter().any(|session| session == answer));
    Ok((any_hit, recall_all, latency_ms))
}

/// Empties the haystack of the previous question, keeping the project and the
/// schema: deleting a memory drops its search row through the trigger.
async fn clear_haystack(db: &saispace_core::Db) -> CliResult<()> {
    sqlx::query("DELETE FROM memories")
        .execute(db.pool())
        .await
        .map_err(saispace_core::CoreError::from)?;
    Ok(())
}

/// Nearest-rank percentile over already sorted samples.
pub(crate) fn percentile_ms(sorted: &[f64], ratio: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = (ratio.clamp(0.0, 1.0) * count_to_f64(sorted.len())).ceil();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let index = (rank as usize)
        .saturating_sub(1)
        .min(sorted.len().saturating_sub(1));
    sorted[index]
}

fn mean_ms(samples: &[f64]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    samples.iter().sum::<f64>() / count_to_f64(samples.len())
}

fn build_report(
    dataset: Dataset,
    file: String,
    totals: &mut Totals,
    large: bool,
) -> LongMemEvalReport {
    let questions = totals.evaluated;
    let ratio = |hits: usize| {
        if questions == 0 {
            0.0
        } else {
            count_to_f64(hits) / count_to_f64(questions)
        }
    };
    totals.latencies.sort_by(f64::total_cmp);
    let latency_ms_p50 = median_ms(&mut totals.latencies);
    let latency_ms_p95 = percentile_ms(&totals.latencies, 0.95);
    let mut ingest = std::mem::take(&mut totals.ingest);
    ingest.sort_by(f64::total_cmp);
    LongMemEvalReport {
        dataset: dataset.name(),
        file,
        questions,
        skipped: totals.skipped,
        top_k: TOP_K,
        any_hit_at_5: ratio(totals.any_hit),
        recall_all_at_5: ratio(totals.recall_all),
        latency_ms_p50,
        latency_ms_p95,
        latency_ms_mean: large.then(|| mean_ms(&totals.latencies)),
        ingest_ms_p50: large.then(|| median_ms(&mut ingest)),
        database_bytes: totals.database_bytes,
    }
}

fn print_table(report: &LongMemEvalReport, label: &str) {
    crate::out!("{} retrieval · {}", label, report.file);
    crate::out!("");
    crate::out!("{:<20} {:>14}", "Metric", "Value");
    crate::out!("{}", "─".repeat(36));
    let row = |label: &str, value: String| {
        crate::out!("{:<20} {:>14}", label, value);
    };
    row(
        &format!("any-hit@{}", report.top_k),
        format!("{:.3}", report.any_hit_at_5),
    );
    row(
        &format!("recall-all@{}", report.top_k),
        format!("{:.3}", report.recall_all_at_5),
    );
    row("latency p50", format!("{:.2} ms", report.latency_ms_p50));
    row("latency p95", format!("{:.2} ms", report.latency_ms_p95));
    if let Some(mean) = report.latency_ms_mean {
        row("latency mean", format!("{mean:.2} ms"));
    }
    if let Some(ingest) = report.ingest_ms_p50 {
        row("ingest p50", format!("{ingest:.2} ms"));
    }
    if let Some(bytes) = report.database_bytes {
        #[allow(clippy::cast_precision_loss)]
        row("database", format!("{:.1} MB", bytes as f64 / 1_048_576.0));
    }
    crate::out!("");
    crate::out!(
        "{} questions evaluated, {} skipped",
        report.questions,
        report.skipped
    );
}

/// Runs the `LongMemEval` evaluation: no recording, no comparison.
///
/// `longmemeval-s` keeps one in-memory database per question. `longmemeval-m`
/// (hundreds of sessions, ~1.5M tokens per haystack) indexes into one file
/// database reused across questions, so the run reports the size a haystack
/// leaves on disk.
fn run_longmemeval(
    dataset: Dataset,
    path: &Path,
    json: bool,
    limit: Option<usize>,
) -> CliResult<ExitCode> {
    let content = fs::read_to_string(path).map_err(|err| {
        CliError::Usage(format!(
            "cannot read {} file {}: {err}",
            dataset.name(),
            path.display()
        ))
    })?;
    let mut items: Vec<LongMemEvalItem> = serde_json::from_str(&content).map_err(|err| {
        CliError::Usage(format!(
            "invalid {} JSON in {}: {err}",
            dataset.name(),
            path.display()
        ))
    })?;
    if items.is_empty() {
        return Err(CliError::Usage(format!(
            "the {} file {} has no questions",
            dataset.name(),
            path.display()
        )));
    }
    if let Some(limit) = limit {
        items.truncate(limit.max(1));
    }

    let large = dataset == Dataset::LongMemEvalM;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let mut totals = runtime.block_on(evaluate_all(&items, large))?;
    let file = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("longmemeval.json")
        .to_string();
    let report = build_report(dataset, file, &mut totals, large);

    if json {
        crate::out!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print_table(&report, dataset.label());
    }
    Ok(ExitCode::SUCCESS)
}

async fn evaluate_all(items: &[LongMemEvalItem], large: bool) -> CliResult<Totals> {
    let mut totals = Totals::default();
    if large {
        let temp = tempfile::tempdir()?;
        let path: PathBuf = temp.path().join("longmemeval-m.db");
        let db = saispace_core::Db::open(&path).await?;
        let project = db
            .create_project(saispace_core::models::CreateProjectInput {
                name: PROJECT_NAME.to_string(),
                path: PROJECT_PATH.to_string(),
            })
            .await?;
        for item in items {
            if item.answers().is_empty() {
                totals.skipped += 1;
                continue;
            }
            clear_haystack(&db).await?;
            let start = Instant::now();
            let map = ingest(&db, item, project.id).await?;
            totals.ingest.push(start.elapsed().as_secs_f64() * 1000.0);
            let (any_hit, recall_all, latency_ms) =
                score_question(&db, item, project.id, &map).await?;
            totals.evaluated += 1;
            totals.any_hit += usize::from(any_hit);
            totals.recall_all += usize::from(recall_all);
            totals.latencies.push(latency_ms);
        }
        totals.database_bytes = Some(database_bytes(&db, &path).await);
        return Ok(totals);
    }

    for item in items {
        if item.answers().is_empty() {
            totals.skipped += 1;
            continue;
        }
        let (db, project_id) = setup_bench_db(PROJECT_NAME, PROJECT_PATH).await?;
        let map = ingest(&db, item, project_id).await?;
        let (any_hit, recall_all, latency_ms) = score_question(&db, item, project_id, &map).await?;
        totals.evaluated += 1;
        totals.any_hit += usize::from(any_hit);
        totals.recall_all += usize::from(recall_all);
        totals.latencies.push(latency_ms);
    }
    Ok(totals)
}

/// Size of the database file plus its write-ahead log after a checkpoint, so
/// the number is the haystack's, not a pending transaction's.
async fn database_bytes(db: &saispace_core::Db, path: &Path) -> u64 {
    let _ = sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
        .execute(db.pool())
        .await;
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    let wal_bytes = std::fs::metadata(wal).map_or(0, |meta| meta.len());
    std::fs::metadata(path).map_or(0, |meta| meta.len()) + wal_bytes
}

#[cfg(test)]
mod tests {
    use super::{CHUNK_CHARS, Dataset, chunks};

    #[test]
    fn long_sessions_are_split_and_blank_ones_dropped() {
        let pieces = chunks(&"word ".repeat(10_000));
        assert!(pieces.len() >= 3, "{}", pieces.len());
        assert!(pieces.iter().all(|p| p.chars().count() <= CHUNK_CHARS));
        assert_eq!(chunks("  \n ").len(), 0);
        assert_eq!(chunks("a\nb"), ["a\nb"]);
    }

    #[test]
    fn datasets_parse_their_names_and_reject_others() {
        assert_eq!(Dataset::parse("longmemeval-s"), Ok(Dataset::LongMemEvalS));
        assert_eq!(Dataset::parse("LongMemEval_M"), Ok(Dataset::LongMemEvalM));
        assert_eq!(Dataset::parse("locomo"), Ok(Dataset::Locomo));
        assert_eq!(Dataset::parse(" longmemeval "), Ok(Dataset::LongMemEvalS));
        let err = Dataset::parse("squad").expect_err("unknown");
        assert!(err.contains("longmemeval-m"), "{err}");
    }
}
