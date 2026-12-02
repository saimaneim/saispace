# Prompt 1 discrepancies

Checked at `v0.2.0` (`11f409a`).

1. **`memory_anchors` already exists and is not symbol-based.**
   `20261208000000_memory_anchors.sql` created `memory_anchors(memory_id BLOB,
   repo_root, file_path, anchor_commit, blob_sha, staleness_state,
   created_at)` with PK `(memory_id, repo_root, file_path)`. Prompt 1 assumes
   it is a new table with `id`, `symbol_id`, `anchor_kind` and
   `UNIQUE(memory_id, symbol_id)`.
   Adaptation proposed: keep it as the legacy file-anchor table, add
   `symbol_anchors` for the new model, and teach the reader to prefer symbol
   anchors; rename only if a breaking migration is approved.

2. **`memories.id` is `TEXT` (UUID), not `INTEGER`.**
   The new `memory_anchors.memory_id` cannot be `INTEGER` without changing
   every memory and foreign key. Adaptation: use `TEXT` with
   `REFERENCES memories(id)`.

3. **No `tests/fixtures/db/v0_2_0.sqlite`.**
   The fixture directory only has `v0_1_0.sqlite`. Adaptation: generate and
   commit `v0_2_0.sqlite` from tag `v0.2.0` (20 migrations) before adding the
   new migrations.

4. **No top-level `sai search` or `sai anchor`.**
   Search is `sai memory search`; file anchors are `sai memory anchors`.
   Adaptation: add the spec's `sai anchor ...` as a new top-level command and
   leave `sai memory search` untouched.

5. **`ignore` is only a dependency of `saispace-rules`, not the workspace.**
   Adaptation: add `ignore` and the tree-sitter crates at workspace level with
   the same minor.

6. **`mem_anchor_status` is absent; 23 MCP tools exist.**
   Adaptation: add the tool and regenerate the snapshot; `rmcp` still exposes
   no `outputSchema`, so document its response in `docs/mcp-contract.md`.

7. **Existing file-anchor code is line/commit based, not symbol based.**
   `memory_anchors.rs` uses `git diff` and file paths. Adaptation: keep it for
   `anchor_kind=file` compatibility and add a symbol path next to it.
