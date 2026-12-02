# saispace project instructions

- English first: code, identifiers, comments, docs, CLI output, commits, PR titles and bodies, and review replies are in English. The desktop app and TUI default to English with Spanish as an option. Chat with the user in their language.
- Do not `git commit` or `git push` unless asked.
- Do not touch parts of the repo outside the task. If something cannot be verified, say so.
- Verification is automatic: `.githooks/pre-push` (enable with `git config core.hooksPath .githooks`) and CI run fmt, clippy, tests, `sai check` and `sai bench --compare`. When preparing a PR, record a baseline with `sai bench --record` and put the deltas in the summary.
- If you finish without pushing, run `.githooks/pre-push` by hand before calling the work done.
- Each git worktree builds into its own `target/`: sharing one across branches mixes crate artifacts.
- Docs follow code: `.agents/links/*-drift.toml` names the docs each part of the code feeds. `sai drift check --changed` opens a review when a watched input changes without its target, and `sai link check` keeps versions, generated blocks and doc sets in step. `crates/cli/tests/docs_tests.rs` fails when the README or `docs/` misses a command or an agent.

