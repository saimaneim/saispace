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
sai bench --dataset longmemeval-s|longmemeval-m|locomo --input <PATH> [--limit N] [--json]
sai bench --external-longmemeval <PATH> [--json]   # same as --dataset longmemeval-s
```

`--compare` fails when a quality ratio drops more than 0.01 or when the index
or MCP surface grows more than 3%; CI runs it on every push.

## External runs

`--dataset` runs the retrieval stack against a local JSON file; the datasets
are not in the repo, so the path is always passed with `--input`.
`--external-longmemeval <PATH>` still works as an alias for
`--dataset longmemeval-s`. `--limit N` keeps the first N questions (or the
first N conversations for LoCoMo), which is the practical way to try
LongMemEval-M: its full file is 2.7 GB and each question indexes ~1.5M
tokens.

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

## Measured: LongMemEval-M (first 10 questions)

The full file is 2.7 GB and one question indexes about 1.5M tokens, so this
run was taken from the first ten questions extracted from the published
`longmemeval_m` file:

| Metric | Value |
|---|---|
| any-hit@5 | 1.000 |
| recall-all@5 | 1.000 |
| query latency p50 | 46.5 ms |
| query latency p95 | 67.1 ms |
| indexing p50 per question | 937 ms |
| database after the last haystack | 29.2 MB |

The ten questions are the easiest part of the file, so treat the quality as
an upper bound until the whole set runs. Latency is honest: each question
indexes ~5,000 turns, and search pays for ranking and snippet work over the
matches (see "Where the time goes").

## Measured: LoCoMo

Run on 2026-12-01 against the published `locomo10.json` (10 conversations,
1,536 questions with evidence plus 446 adversarial, 4 skipped for having no
evidence), retrieval only, one in-memory database per conversation:

| Category | N | any-hit@5 | recall-all@5 | any-hit@10 | recall-all@10 |
|---|---|---|---|---|---|
| all | 1,536 | 0.486 | 0.398 | 0.558 | 0.460 |
| multi-hop | 282 | 0.333 | 0.035 | 0.408 | 0.071 |
| temporal | 321 | 0.564 | 0.511 | 0.637 | 0.567 |
| open-domain | 92 | 0.261 | 0.130 | 0.326 | 0.174 |
| single-hop | 841 | 0.532 | 0.505 | 0.601 | 0.570 |
| adversarial | 446 | 0.518 | 0.504 | 0.574 | 0.538 |

Query latency p50 3.7 ms, p95 4.3 ms. Multi-hop questions name several
pieces of evidence, so recall-all is naturally low when every memory is a
single turn; the adversarial row is there for completeness and never joins
the aggregate.

## Daily KPIs

`sai kpi` records daily snapshots (memories by kind, corrections, recall
hits, trigger coverage) and prints the trend. `sai kpi --json` is meant for
dashboards.
