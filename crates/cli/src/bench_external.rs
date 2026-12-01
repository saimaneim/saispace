//! Opt-in retrieval benchmark on a local LongMemEval-S file.
//!
//! It reuses the bench database setup, search and latency helpers, but runs
//! in fully isolated in-memory databases: it never touches the real
//! `saispace.db`, the fixtures or `bench/history.jsonl`.

use crate::{CliError, CliResult};
use saispace_core::models::{MemoryKind, SaveMemoryInput, SearchKind};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use super::{count_to_f64, median_ms, setup_bench_db};

const TOP_K: usize = 5;
const PROJECT_NAME: &str = "longmemeval-s";
const PROJECT_PATH: &str = "/bench/longmemeval-s";
/// Below the memory content cap: longer sessions are stored in pieces.
const CHUNK_CHARS: usize = 15_000;
/// Enough hits that a session split in pieces still fills the top 5.
const SEARCH_LIMIT: i64 = 50;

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
pub struct ExternalReport {
    /// File name only, never the full path.
    pub file: String,
    pub questions: usize,
    pub skipped: usize,
    pub top_k: usize,
    pub any_hit_at_5: f64,
    pub recall_all_at_5: f64,
    pub latency_ms_p50: f64,
    pub latency_ms_p95: f64,
}

#[derive(Default)]
struct Totals {
    evaluated: usize,
    skipped: usize,
    any_hit: usize,
    recall_all: usize,
    latencies: Vec<f64>,
}

/// Seeds one fresh in-memory database per question, retrieves the top 5 and
/// returns whether any and all answer sessions made it in, plus the search
/// latency in milliseconds.
async fn score_item(item: &LongMemEvalItem) -> CliResult<(bool, bool, f64)> {
    let (db, project_id) = setup_bench_db(PROJECT_NAME, PROJECT_PATH).await?;
    let mut id_to_session = HashMap::new();
    for (session_id, text) in item.haystack() {
        for content in chunks(&text) {
            let saved = db
                .save_memory(SaveMemoryInput {
                    project_id: Some(project_id),
                    project_name: None,
                    kind: MemoryKind::Note,
                    title: session_id.clone(),
                    content,
                    topic_key: None,
                })
                .await?;
            id_to_session.insert(saved.id, session_id.clone());
        }
    }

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

async fn evaluate_all(items: &[LongMemEvalItem]) -> CliResult<Totals> {
    let mut totals = Totals::default();
    for item in items {
        if item.answers().is_empty() {
            totals.skipped += 1;
            continue;
        }
        let (any_hit, recall_all, latency_ms) = score_item(item).await?;
        totals.evaluated += 1;
        totals.any_hit += usize::from(any_hit);
        totals.recall_all += usize::from(recall_all);
        totals.latencies.push(latency_ms);
    }
    Ok(totals)
}

/// Nearest-rank percentile over already sorted samples.
fn percentile_ms(sorted: &[f64], ratio: f64) -> f64 {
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

fn build_report(file: String, totals: &mut Totals) -> ExternalReport {
    let questions = totals.evaluated;
    let any_hit_at_5 = if questions == 0 {
        0.0
    } else {
        count_to_f64(totals.any_hit) / count_to_f64(questions)
    };
    let recall_all_at_5 = if questions == 0 {
        0.0
    } else {
        count_to_f64(totals.recall_all) / count_to_f64(questions)
    };
    totals.latencies.sort_by(f64::total_cmp);
    ExternalReport {
        file,
        questions,
        skipped: totals.skipped,
        top_k: TOP_K,
        any_hit_at_5,
        recall_all_at_5,
        latency_ms_p50: median_ms(&mut totals.latencies),
        latency_ms_p95: percentile_ms(&totals.latencies, 0.95),
    }
}

fn print_table(report: &ExternalReport) {
    crate::out!("LongMemEval-S retrieval · {}", report.file);
    crate::out!("");
    crate::out!("{:<20} {:>10}", "Metric", "Value");
    crate::out!("{}", "─".repeat(32));
    crate::out!(
        "{:<20} {:>10}",
        format!("any-hit@{}", report.top_k),
        format!("{:.3}", report.any_hit_at_5)
    );
    crate::out!(
        "{:<20} {:>10}",
        format!("recall-all@{}", report.top_k),
        format!("{:.3}", report.recall_all_at_5)
    );
    crate::out!(
        "{:<20} {:>10}",
        "latency p50",
        format!("{:.2} ms", report.latency_ms_p50)
    );
    crate::out!(
        "{:<20} {:>10}",
        "latency p95",
        format!("{:.2} ms", report.latency_ms_p95)
    );
    crate::out!("");
    crate::out!(
        "{} questions evaluated, {} skipped",
        report.questions,
        report.skipped
    );
}

/// Runs only the external evaluation: no recording, no comparison.
pub fn run(path: &Path, json: bool) -> CliResult<ExitCode> {
    let content = fs::read_to_string(path).map_err(|err| {
        CliError::Usage(format!(
            "cannot read LongMemEval file {}: {err}",
            path.display()
        ))
    })?;
    let items: Vec<LongMemEvalItem> = serde_json::from_str(&content).map_err(|err| {
        CliError::Usage(format!(
            "invalid LongMemEval JSON in {}: {err}",
            path.display()
        ))
    })?;
    if items.is_empty() {
        return Err(CliError::Usage(format!(
            "the LongMemEval file {} has no questions",
            path.display()
        )));
    }

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let mut totals = runtime.block_on(evaluate_all(&items))?;
    let file = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("longmemeval.json")
        .to_string();
    let report = build_report(file, &mut totals);

    if json {
        crate::out!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print_table(&report);
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::{CHUNK_CHARS, chunks};

    #[test]
    fn long_sessions_are_split_and_blank_ones_dropped() {
        let pieces = chunks(&"word ".repeat(10_000));
        assert!(pieces.len() >= 3, "{}", pieces.len());
        assert!(pieces.iter().all(|p| p.chars().count() <= CHUNK_CHARS));
        assert_eq!(chunks("  \n ").len(), 0);
        assert_eq!(chunks("a\nb"), ["a\nb"]);
    }
}
