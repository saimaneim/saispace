# feat(anchor): symbol-level staleness with tree-sitter

## Summary

Replace file-level staleness with deterministic symbol-level anchors for Rust,
Python, TypeScript/JavaScript and Go. A memory is marked stale only when the
body or signature hash of its symbol changed; comments, whitespace and
reformatting stay fresh. tree-sitter runs locally, with no LLM or network in the
read path.

## Closeout

| Item | State | Evidence | Decision |
| --- | --- | --- | --- |
| 1. Save latency | Closed | 5 runs per series, first discarded: v0.2.0 median 6.162 ms vs branch 5.974 ms (-3.05%) | Measurement noise / improvement; no profile, no issue |
| 2. Corpus | Closed | Synthetic corpus documented (10 comments + 10 literal changes). Ripgrep real run: `checked=177 false_positives=0 false_negatives=not_labeled` | Option B: FP is automatic; FN needs human labels and is not claimed |
| 3. README | Closed | End-to-end flow executes and shows `fresh` → `stale`; hashes in the README are placeholders (`<hash>`, `<sha>`) for stability across environments | Documented |
| 4. Backfill | Closed | `anchor_backfill` test; `symbol_anchors` stays at 0 rows, legacy file anchor remains | Policy B: moved symbols need manual re-anchoring |
| 5. MCP read-only | Closed | `mem_anchor_status_is_read_only` via real MCP handler; snapshots of `symbols`, `memory_anchors`, `symbol_anchors`, `symbol_parse_meta` are equal | Confirmed read-only |
| 6. Explain | Closed | Output includes `anchor_hash`, `current_hash`, `reason` and commit. `anchor_explain_shows_hashes_and_commit` passes | Commit is file-level approximation; documented |

## Corpus methodology

The 20-commit corpus in `crates/core/tests/anchor_corpus.rs` is synthetic:
10 commits add only a comment and 10 change a body literal. It covers the
comment and body change cases, not general history.

`crates/core/tests/anchor_corpus_real_history.rs` runs against a local clone via
`SAI_REAL_REPO` and is `#[ignore]` by default. On a 30-commit ripgrep clone it
anchored 177 symbols and reported:

```text
checked=177 false_positives=0 false_negatives=not_labeled
```

False positives are automatic: two symbols with the same body hash are expected
fresh. False negatives require a human label for every symbol; no such ground
truth was produced, so the test reports `not_labeled` instead of claiming zero.
The real sample was not verified to contain pure cosmetic commits; that
coverage comes from the synthetic corpus.

## Known limitations

- A symbol moved to another file keeps a legacy `file` anchor and requires
  manual re-anchoring (Policy B).
- `sai anchor explain` uses `git log -1 -- <file>`: it reports the last commit
  that touched the file, not necessarily the exact symbol range.
- The real-history corpus does not verify cosmetic-only coverage.

## How to test

```sh
cargo test --locked
cargo clippy --all-targets -- -D warnings
cargo fmt --all --check

cargo test -p saispace-core --test upgrade_from_v0_2_0
cargo test -p saispace-core --test anchor_corpus -- --nocapture
cargo test -p saispace-core --test anchor_normalize_props
cargo test -p saispace-core --test anchor_backfill

SAI_REAL_REPO=/path/to/repo cargo test -p saispace-core \
  --test anchor_corpus_real_history -- --ignored --nocapture

SAI="$PWD/target/release/sai" scripts/anchor-bench.sh 5
```

## Scope confirmation

- No performance fix is mixed in: item 1 was noise/improvement, median -3.05%.
- Adds the additive `symbols` / `symbol_anchors` / `symbol_parse_meta` migration; `upgrade_from_v0_2_0` covers it.
- No existing MCP API changed; only additive `mem_anchor_status` was added.
- No UI changes, no call-graph, no hybrid retrieval, no crypto changes.

See [docs/symbol-anchoring.md](https://github.com/saimaneim/saispace/blob/feat/symbol-anchors/docs/symbol-anchoring.md) and
[CHANGELOG.md](https://github.com/saimaneim/saispace/blob/feat/symbol-anchors/CHANGELOG.md).
