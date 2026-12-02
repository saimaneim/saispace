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

## Where the time goes (1,000 memories, release build)

`--compare` guards the trend; these are the numbers behind it, measured on
2026-12-01 with the release profile (thin LTO, one codegen unit):

| Path | Before | Now |
|---|---|---|
| context p50 | 17.9 ms | 2.0 ms |
| save p50 | 3.94 ms | 1.1 ms |
| search p50 | 1.66 ms | ~1.9 ms |
| `sai memory list` after 300 saves | 35 ms | 13 ms |
| write-ahead log after 300 saves | 24 MB | 82 KB |
| listing 200 memories (4,000 across 20 projects) | 6.2 ms | 4.0 ms |

The context no longer decodes 200 rows to show a dozen: it asks for
preferences, pinned memories and the newest summaries, plus the newest
ordinary rows, each with a plain equality that `EXPLAIN QUERY PLAN` resolves
through `idx_memories_active`. `recent_memories` uses the same split. The
write-ahead log is truncated when a one-shot command ends, because every new
process rebuilds its index by scanning the file.

What is left is the engine, not dead code: an FTS5 search with `bm25` over
every match costs 1-2 ms with 1,000 memories, and starting the process costs
~3.9 ms. A hundred-fold gain on these paths would need a different search engine or a
resident daemon. Latency metrics are informational: `--compare` gates quality
ratios and index size, not these timings, so they are a reference point rather
than a regression gate.

## Daily KPIs

`sai kpi` records daily snapshots (memories by kind, corrections, recall
hits, trigger coverage) and prints the trend. `sai kpi --json` is meant for
dashboards.
