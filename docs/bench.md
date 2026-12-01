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
sai bench --external-longmemeval <PATH> [--json]
```

`--compare` fails when a quality ratio drops more than 0.01 or when the index
or MCP surface grows more than 3%; CI runs it on every push.

## External run: LongMemEval-S

`--external-longmemeval` runs the retrieval stack against a local
LongMemEval-S JSON file (the dataset is not in the repo). Each question gets
its own in-memory database and one note per haystack session; sessions over
15,000 characters become several notes, and hits are deduplicated by session
before scoring. It scores the top 5 with `any-hit@5` and `recall-all@5`,
reports p50/p95 query latency, questions evaluated and skipped items, and
never records history, compares against a baseline or touches your database.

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
