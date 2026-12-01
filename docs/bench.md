# Benchmarks

`sai bench` runs deterministic fixtures from `bench/fixtures/` and
`bench/holdout/` against a throwaway database; it never touches yours.

It covers:

- correction detection (train, holdout and false-positive rate)
- Stop hook accuracy
- error-trigger recall
- FTS5 search quality (`Recall@5`, `MRR`, `Precision@1`)
- duplicate detection
- secret scrubbing precision and recall
- session index size and MCP schema surface
- 1,000-memory latencies for search, save and context

```sh
sai bench              # summary table
sai bench --json       # machine-readable report
sai bench --compare    # compare against bench/history.jsonl (fails on regressions)
sai bench --record     # append a baseline entry to bench/history.jsonl
sai bench --dataset longmemeval-s|longmemeval-m|locomo --input <PATH> [--json]
sai bench --external-longmemeval <PATH> [--json]   # same as --dataset longmemeval-s
```

`--compare` fails when a quality ratio drops more than 0.01 or when the index
or MCP surface grows more than 3%; CI runs it on every push.

## External runs

`--dataset` runs the retrieval stack against a local JSON file; the datasets
are not in the repo, so the path is always passed with `--input`.
`--external-longmemeval <PATH>` still works as an alias for
`--dataset longmemeval-s`.

None of these record history, compare against a baseline or touch your
database.

### LongMemEval-S

Each question gets its own in-memory database and one note per haystack
session; sessions over 15,000 characters become several notes, and hits are
deduplicated by session before scoring. It scores the top 5 with
`any-hit@5` and `recall-all@5`, and reports p50/p95 query latency, questions
evaluated and skipped items.

```sh
sai bench --dataset longmemeval-s --input longmemeval_s.json [--json]
```

### LongMemEval-M

The same parser and scoring with the larger haystacks (~500 sessions per
question). Instead of a database per question it indexes into one file
database in a temporary directory, reused across questions, so the run also
reports the median indexing time per question and the size a haystack leaves
on disk.

```sh
sai bench --dataset longmemeval-m --input longmemeval_m.json [--json]
```

### LoCoMo

```sh
sai bench --dataset locomo --input locomo10.json [--json]
```

Each conversation is indexed in its own in-memory database, one memory per
turn, with the turn's `dia_id` (`D1:3`) as the memory title. Every question is
scored by matching its `evidence` ids against the returned `dia_id`s at 5 and
10 results: `any-hit@k` (at least one evidence id found) and `recall-all@k`
(all of them found).

The table splits the metrics by LoCoMo category (multi-hop, temporal,
open-domain, single-hop). Adversarial questions are reported on their own
line and never join the aggregate, and questions without evidence are counted
as skipped. The JSON output carries the same breakdown under `categories` and
`adversarial`.

The parser accepts the published `locomo10.json` shape (sessions keyed
`session_1`, `session_2`, ... with turns keyed by number) and a list of
session objects with a `turns` list.

## Measured: LongMemEval-S

Run on 2026-12-01 against `longmemeval_s` (500 questions, 0 skipped), one
in-memory database per question, retrieval only (not question answering):

| Metric | Value |
|---|---|
| any-hit@5 | 0.952 |
| recall-all@5 | 0.756 |
| query latency p50 | 4.83 ms |
| query latency p95 | 6.23 ms |

## Daily KPIs

`sai kpi` records daily snapshots (memories by kind, corrections, recall
hits, trigger coverage) and prints the trend. `sai kpi --json` is meant for
dashboards.
