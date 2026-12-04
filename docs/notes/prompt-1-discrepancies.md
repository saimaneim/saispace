# Prompt 1 discrepancies

Checked at `v0.2.0` (`11f409a`).

1. **`memory_anchors` already exists and is not symbol-based.**
   `20261208000000_memory_anchors.sql` created `memory_anchors(memory_id BLOB,
   repo_root, file_path, anchor_commit, blob_sha, staleness_state,
   created_at)` with PK `(memory_id, repo_root, file_path)`. Prompt 1 assumes
   it is a new table with `id`, `symbol_id`, `anchor_kind` and
   `UNIQUE(memory_id, symbol_id)`.
   Resolved: it stays as the legacy file-anchor table; the new model is
   `symbol_anchors`. `--kind file` keeps writing the old table.

2. **`memories.id` is `TEXT` (UUID), not `INTEGER`.**
   The new `symbol_anchors.memory_id` uses `TEXT` with
   `REFERENCES memories(id)`.

3. **No `tests/fixtures/db/v0_2_0.sqlite`.**
   Resolved: `v0_2_0.sqlite` was generated from tag `v0.2.0` (20 migrations)
   before the new migrations; `upgrade_from_v0_2_0` covers 20 → 23.

4. **No top-level `sai search` or `sai anchor`.**
   Resolved: the new top-level `sai anchor ...` command was added; `sai memory
   search` and `sai memory anchors` are unchanged.

5. **`ignore` is only a dependency of `saispace-rules`, not the workspace.**
   Resolved: `ignore`, `tree-sitter` and the grammar crates are workspace
   dependencies with exact pins; `docs/deps.md` records the matrix.

6. **`mem_anchor_status` is absent; 23 MCP tools exist.**
   Resolved: `mem_anchor_status` is in the snapshot; its response is documented
   in `docs/mcp-contract.md`, since `rmcp` exposes no `outputSchema`.

7. **Existing file-anchor code is line/commit based, not symbol based.**
   `memory_anchors.rs` keeps using `git diff` for `anchor_kind=file`; the
   symbol path lives in `anchor/` and `db/symbol_anchors.rs`.
