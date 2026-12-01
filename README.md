# saispace

Local project memory, static check engine and two-level plan for AI coding agents. One SQLite database, four interfaces:

- **`sai`** — CLI for memories, `sai check`, goals/tasks, KPIs, benchmarks and stored secrets.
- **`saispace-mcp`** — MCP server over stdio exposing the same database to agents.
- **`sai tui`** — read-only terminal browser for memories, links, plan, history and status (EN/ES).
- **Desktop app** — Tauri 2 application over the same database.

The database lives at `~/.local/share/saispace/saispace.db` (override with `SAISPACE_DB_PATH`). Anything written from one interface is visible in the others. Projects are resolved from `SAISPACE_PROJECT`, `.saispace.toml`, or the git root (linked worktrees resolve to their main checkout).

## Measured baseline

| Metric | Value (`sai bench`) |
|---|---|
| Correction detection | precision 0.990, recall 0.888, F1 0.936 (holdout F1 0.652) |
| Stop hook accuracy | 1.000 on `bench/fixtures/transcripts` |
| Error recall by trigger | precision 1.000, coverage 1.000 |
| Search quality (FTS5) | Recall@5 0.933, MRR 0.889 on 30 queries |
| Duplicate detection | precision 1.000, recall 0.750 |
| Session index size | 2,889 bytes (~723 tokens) |
| MCP fixed surface | ~2,614 tokens across tool schemas |
| Latency, 1,000 memories (release) | search p50 1.2 ms, save p50 4.4 ms, context p50 26 ms |
| Storage | local SQLite (WAL mode); no server or account |
| Credential handling | secret scrubbing before persistence; ChaCha20-Poly1305 vault |
| Migration | `sai import engram`, `sai import claude-mem` and `sai import claude-code` keep topics and dates |

Benchmark metrics run against deterministic fixtures in `bench/fixtures/` and `bench/holdout/` without touching the user database. Run `sai bench` locally to verify on your hardware.

## Quickstart

```sh
curl -fsSL https://github.com/saimaneim/saispace/releases/latest/download/install.sh | sh
# or with Homebrew (sai and saispace-mcp; macOS and Linux x64):
#   brew tap saimaneim/saispace https://github.com/saimaneim/saispace && brew install saimaneim/saispace/saispace
sai setup claude        # or any of: opencode, cursor, windsurf, vscode, codex, gemini-cli, antigravity,
                        # claude-desktop, zed, cline, roo-code, kilo-code, amp, qwen-code, crush,
                        # kiro, junie, copilot-cli, droid, continue, lm-studio, manual
sai doctor              # database, index, vault key and connected agents (read-only)
sai demo                # 30-second tour on a throwaway database (never touches your saispace.db)
```

Agents can follow [INSTALL_FOR_AGENTS.md](INSTALL_FOR_AGENTS.md) to install and verify saispace on their own.

## Design and mechanics

- **Trigger-based recall:** memories tagged with `--trigger "<error text>"` are injected on matching tool output/errors once per session; `env:<host>` memories load only in that host.
- **Regression-gated metrics:** `sai bench --compare` fails CI when quality ratios drop beyond 0.01 or index/surface tokens grow beyond 3%; `sai kpi` records daily snapshots.
- **Deterministic repo rules:** `.agents/checks/*.toml` rules run in parallel via `sai check` with zero prompt tokens.
- **Secret isolation:** credentials matching known formats or vault names are redacted before writing to SQLite; stored secrets are injected only via `sai secret run` with per-agent approval and output masking; `sai memory purge` deletes a memory and vacuums traces.
- **Git-backed sync:** `sai sync export | import` shares non-personal project memories via `.saispace/sync/`.

## Workspace

```text
crates/core     Database, migrations, models, FTS5 search, secret vault
crates/cli      `sai` binary
crates/mcp      `saispace-mcp` binary (rmcp, stdio transport)
crates/rules    Rule engine for `.agents/checks` (`sai check`)
crates/tui      Terminal viewer (`sai tui`)
apps/desktop    Tauri 2 desktop app (React + Vite frontend, Rust backend)
integrations/   Agent integrations (OpenCode plugin, Codex/Cursor/Windsurf docs)
```

## Requirements

- Rust stable (edition 2024)
- [Bun](https://bun.sh) for `apps/desktop` and `integrations/opencode`
- Tauri 2 system dependencies to build the desktop app

## Build and install

```sh
cargo build --release -p saispace-cli -p saispace-mcp

cargo install --path crates/cli   # installs `sai`
cargo install --path crates/mcp   # installs `saispace-mcp`
```

Desktop app:

```sh
cd apps/desktop   # needs Bun 1.4.5+
bun install
bunx tauri dev      # or: bunx tauri build
```

Releases are cut by [release-please](https://github.com/googleapis/release-please): merges to `main` feed an open release PR (version bump and changelog from the Conventional Commits), and merging that PR tags `vX.Y.Z` and publishes it with `sai`, `saispace-mcp` and the desktop app (`saispace`) for linux-x64, macos-arm64, macos-x64 and windows-x64, plus `SHA256SUMS`, `install.sh` and the Homebrew formula, which is also committed to `Formula/`. `sai upgrade` (`update` alias) installs the latest one next to the running `sai`; `sai upgrade --check` checks without installing; `sai --version` prints the version and commit.

## Tests

```sh
cargo test --workspace

cd apps/desktop   # needs Bun 1.4.5+
bun run check   # typecheck (`bun check --no-script`)
bun run lint    # bun lint + bun fmt --check
bun test        # frontend end-to-end tests
```

## Benchmark

`sai bench` evaluates correction detection (train + holdout + false-positive rate), Stop hook accuracy, error-trigger recall, FTS5 search quality (`Recall@5`, `MRR`, `Precision@1`), duplicate detection, secret scrubbing precision/recall, session index size, MCP schema surface and 1,000-memory latencies against `bench/fixtures/`.

```sh
sai bench              # summary table
sai bench --json       # machine-readable report
sai bench --compare    # compare against bench/history.jsonl (fails on regressions)
sai bench --record     # append a baseline entry to bench/history.jsonl
sai bench --external-longmemeval <PATH> [--json]   # opt-in LongMemEval-S run
```

`--external-longmemeval` runs the retrieval stack against a local LongMemEval-S JSON file (the dataset is not in the repo): one isolated in-memory database per question and one note per haystack session (sessions over 15,000 characters become several notes, and hits are deduplicated by session before scoring). It scores the top 5 with `any-hit@5` and `recall-all@5`, reports p50/p95 query latency, questions evaluated and skipped items, and never records history, compares against a baseline or touches your database.

## Usage

### CLI

```sh
$ sai memory save --kind decision --topic architecture/storage \
    --title "SQLite as single store" \
    --content "CLI, MCP and desktop share one SQLite DB."
90f0ad12  2026-11-25  [Decision] SQLite as single store  (saispace)

$ sai memory search "sqlite"
Memory  90f0ad12  SQLite as single store

$ sai memory get 90f0ad12   # short id (last 8 hex digits) or full id; shows links
$ sai memory connect 90f0ad12 1ae0c0f3 --relation depends_on
$ sai memory merge 90f0ad12 55b298f2 --title "…" --content -   # archive, never delete
$ sai memory context        # memory index for the current project
$ sai check                 # run .agents/checks against the repo
$ sai rule add|list|show|rm # manage the rules in .agents/checks
$ sai context src/app.ts    # rules and guides that apply to these files
$ sai plan                  # goals and tasks; sai plan goal|task|done|complete
$ sai secret list|request|set|run|rm   # stored secrets: agents use them with permission, never seeing the value
$ sai tui [--lang en|es]     # browse memories, links, plan, history and status (read-only)
$ sai skills sync           # link .agents/skills into .claude/skills (Claude Code)
$ sai setup opencode        # install the OpenCode plugin
$ sai setup claude          # install the Claude Code memory hooks
$ sai setup rules           # copy ~/.config/saispace/rules.md into every installed agent's global file
$ sai setup cursor          # MCP for any client listed in `sai setup --help` (backs up with .bak)
$ sai doctor [--deep] [--json]
$ sai init [name]           # pin this repo to a project name with .saispace.toml
$ sai memory save --personal …   # personal note: never exported
$ sai memory tidy [--apply] # merge look-alikes, archive surplus sessions, attach orphans
$ sai memory purge <id> --yes    # irreversible, trace-free delete
$ sai sync export | import  # share project memories through .saispace/sync/ (no personal notes, no secrets)
$ sai import engram         # migrate memories and sessions from Engram (read-only)
$ sai import claude-mem     # migrate observations and summaries from claude-mem (read-only)
$ sai import claude-code [--path DIR] [--project NAME] [--dry-run]   # corrections, resolved errors and summaries from ~/.claude/projects (read-only; known credential formats and vault names are redacted, so review imported summaries before syncing)
$ sai demo [--json]         # search, error recall and checks on a throwaway database
$ sai export obsidian --out ~/vault   # notes with [[wikilinks]] from the memory graph
$ sai kpi                   # daily memory and learning KPIs
$ sai upgrade [--check]     # install latest GitHub release
```

The project is resolved from `SAISPACE_PROJECT`, then the nearest `.saispace.toml`, then the git root. The session context is capped at 8,000 bytes (`--max-bytes` or `SAISPACE_CONTEXT_BYTES`), filled in order: preferences, host lessons, temporary facts, pinned memories, active plan tasks, last session summary and recent titles.

Saving again with the same `--topic` updates the memory instead of creating a duplicate. Mentioning another memory's id or `topic_key` in the content creates a link, and only the latest 3 session summaries per project remain active.

### MCP

Register the server with an MCP client, e.g. Claude Code:

```sh
claude mcp add --scope user saispace -- saispace-mcp
```

Or in a JSON client config:

```json
{
  "mcpServers": {
    "saispace": {
      "command": "saispace-mcp",
      "env": { "SAISPACE_AGENT_NAME": "my-agent" }
    }
  }
}
```

Or run `sai setup <client>` to write the client entry (creates `.bak` before modifying existing configs). Tools include `doctor`, `save_memory`, `search_memory`, `memory_context`, `get_memory`, `link_memories`, `consolidate_memories`, `delete_memory`, `list_projects`, `get_project_context` (re-detects stack), `create_task`, `update_task`, `get_active_plan`, `create_goal`, `update_goal`, `complete_task`, `list_secrets` and `request_secret_access`. Example `save_memory` payload:

```json
{
  "title": "SQLite as single store",
  "content": "CLI, MCP and desktop share one SQLite DB.",
  "kind": "decision",
  "topic_key": "architecture/storage"
}
```

The memory is scoped to the project of the server's working directory, or to `path` / `project_id` if given; `"global": true` makes it cross-project.

## Static checks (`sai check`)

Project rules are TOML files in `.agents/checks/` executed by `sai check` in Rust.

- Match kinds: `forbid`, `require`, `max_lines`, `refs_exist`, `block`, `unused_symbols`, `set_covered`, `element`, `contrast`, and CSS token checks (see [crates/rules/README.md](crates/rules/README.md)).
- Supports glob scoping, file guards (`only_if`, `unless`), line/match exceptions and `within` span filtering.
- `--json` output for agents, `--strict` to fail on warnings; enforced by `.githooks/pre-push` and CI.

```sh
$ sai check                 # all rules
$ sai check src/ --rule ui-no-raw-colors --json
```

## Learning from mistakes

Agents persist lessons as events happen: user corrections map to `preference`; non-obvious tool/runtime failures map to `bugfix` with error triggers.

| When | What saispace does |
|---|---|
| Session starts | Injects the memory index, plus lessons tagged for the active host (`env:<host>`). |
| User corrects the agent | Nudges the agent to save a `preference` memory. |
| Tool call matches a trigger | Injects the matching lesson before retry (once per session). |
| Session ends | Nudges to persist lessons when corrections or repeated errors went unsaved. |

`sai setup claude` installs the Claude Code hooks; the OpenCode plugin handles the same lifecycle events in OpenCode.

## Acknowledgements

Inspired by [Engram](https://github.com/Gentleman-Programming/engram). `sai import engram` migrates an existing Engram database.

## License

MIT, see [LICENSE](LICENSE).

## Security

Report vulnerabilities privately, see [SECURITY.md](SECURITY.md).
