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
file | symbol | expected_from_hashes | got
checked=177 false_positives=0 false_negatives=not_labeled
```

Command:

```sh
SAI_REAL_REPO=/tmp/opencode/ripgrep-real cargo test -p saispace-core \
  --test anchor_corpus_real_history -- --ignored --nocapture
```

False positives are automatic (same hash expected fresh). False negatives are **not labelled**: the test prints `not_labeled` instead of claiming zero. The ripgrep sample is not verified to contain pure cosmetic commits; that coverage comes from the synthetic corpus.

## 3. README

`README.md` now has a `Symbol anchoring (v0.3.0)` section with the full
`init → index → memory → add → refresh → explain → body change → refresh →
stale explain` flow. It was executed literally in
`/tmp/opencode/anchor-readme2` against a clean database; the observed verdicts
were `fresh` and then `stale | body_changed`.

## 4. Backfill

Policy B is documented in `docs/symbol-anchoring.md#backfill-policy-b` and in
the `[Unreleased]` CHANGELOG as a known limitation. Test:

```text
cargo test -p saispace-core --test anchor_backfill
test backfill_keeps_file_anchor_when_symbol_moved ... ok
```

It asserts `symbol_anchors` stays at 0 rows and the legacy `memory_anchors`
row remains.

## 5. MCP read-only

`mem_anchor_status_is_read_only` calls the tool through the real MCP client and
server, then compares exact snapshots of `symbols`, `memory_anchors`,
`symbol_anchors` and `symbol_parse_meta` before and after.

```text
cargo test -p saispace-mcp --test mcp_tests mem_anchor_status_is_read_only
test mem_anchor_status_is_read_only ... ok
```

`write_log` does not exist in v0.3.0; the test carries a comment to add its
snapshot when integrity lands.

## 6. Explain

`sai anchor explain` now prints:

```text
lib.rs:function anchor_hash=43e05... current_hash=dc206... reason=body_changed commit=186dd6...
```

`anchor_explain_shows_hashes_and_commit` asserts `anchor_hash`,
`current_hash`, `reason=body_changed` and a non-empty `commit`. The commit is
the last commit that touched the file; the limitation is documented in
`docs/symbol-anchoring.md#explain-hashes-and-commit`.

The reported `186dd604` was checked in the local fixture
`/tmp/opencode/anchor-readme2/repo`:

```text
186dd60 change body
 .saispace.toml | 1 +
 lib.rs         | 2 +-
2 files changed, 2 insertions(+), 1 deletion(-)
```

`lib.rs` changed exactly the body line from `a + b` to `a + b + 1`.

## Closeout table

| Item | State | Evidence | Decision |
| --- | --- | --- | --- |
| 1. Save latency | Closed | 4 kept runs per series; median 6.162 vs 5.974 ms (-3.05%) | Noise/improvement; no profile, no issue |
| 2. Corpus | Closed | Synthetic documented; ripgrep run `checked=177 false_positives=0 false_negatives=not_labeled` | FP automatic; FN requires human labels |
| 3. README | Closed | End-to-end flow executed; `fresh` then `stale` | Documented |
| 4. Backfill | Closed | `anchor_backfill` test; 0 new `symbol_anchors` rows | Policy B |
| 5. MCP read-only | Closed | Handler test; four table snapshots equal | Read-only confirmed |
| 6. Explain | Closed | Output has anchor/current hash, reason and commit; test | Commit limitation documented |
