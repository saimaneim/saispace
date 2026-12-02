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

The 20-commit corpus is synthetic (10 comment-only, 10 body-literal commits);
it is documented as such in `docs/symbol-anchoring.md`.

Real-history run on a shallow clone of `BurntSushi/ripgrep` (30 commits):

```text
file | symbol | expected | got
checked=177 false_positives=0 false_negatives=0
```

Command:

```sh
SAI_REAL_REPO=/tmp/opencode/ripgrep-real cargo test -p saispace-core \
  --test anchor_corpus_real_history -- --ignored --nocapture
```

False positives and false negatives are counted separately in the test output.

## 3. README

Pending.

## 4. Backfill

Pending.

## 5. MCP read-only

Pending.

## 6. Explain

Pending.
