# Prompt 1.5 closeout

Branch: `feat/symbol-anchors` (local, not pushed).

## 1. Save latency

`sai bench` creates its database with `Db::connect_in_memory()` per process
(`bench.rs::setup_bench_db`), so every run starts from an empty in-memory
database. The WAL/DB is therefore clean per run; only the first invocation was
discarded as warm-up.

Runs collected with the same hardware and separate debug binaries for
`v0.2.0` and `feat/symbol-anchors`.

| Run (kept) | v0.2.0 `latency_save_ms_p50` | branch |
| --- | ---: | ---: |
| 2 | 6.192 | 5.941 |
| 3 | 5.742 | 6.008 |
| 4 | 6.179 | 5.918 |
| 5 | 6.144 | 6.114 |

| Series | Mean | Median | Std dev | Min | Max |
| --- | ---: | ---: | ---: | ---: | ---: |
| v0.2.0 (n=4) | 6.064 | 6.162 | 0.216 | 5.742 | 6.192 |
| branch (n=4) | 5.995 | 5.974 | 0.088 | 5.918 | 6.114 |

Median difference: **-3.05%** (branch faster). No regression, so no profiling
and no fix. No issue needed.

## 2. Corpus

Pending.

## 3. README

Pending.

## 4. Backfill

Pending.

## 5. MCP read-only

Pending.

## 6. Explain

Pending.
