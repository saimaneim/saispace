---
name: saispace-checks
description: Author, scope, test and silence deterministic `.agents/checks/*.toml` rules for `sai check` and `sai context` (forbid, require, max_lines, refs_exist, block, unused_symbols, set_covered, element, contrast, CSS tokens). Use when a repeated, regex-checkable mistake should become a free zero-token rule.
---

# saispace checks

A rule is one TOML file per id. `sai check` scans only files matched by `files`
(globs relative to the repo root), so scope tightly: a broad glob costs time on
every run. Read `crates/rules/README.md` for every field; this is the workflow.

## Author

Prefer the CLI, which validates and prints how many current violations exist:

```sh
sai rule add --id no-unwrap-example \
  --description "No .unwrap() in production" \
  --files 'crates/*/src/**/*.rs' \
  --forbid '\.unwrap\(\)' --stop-at '^\s*#\[cfg\(test\)\]' \
  --guide "Propagate with ? and a typed error"
sai rule list
sai rule rm <id>
```

Write by hand when the kind needs structured fields. `guide` alone makes a
guide-only rule: no findings, surfaced by `sai context`.

| Need | Kind |
| --- | --- |
| A regex is forbidden (first match per line) | `forbid` (`multiline`, `unless_line`, `except`, `within`, `unless_span`, `unless_before`, `stop_at`) |
| A regex must appear in the file | `require` (`{path}`/`{parent}` placeholders) |
| Cap per file | `max_lines` |
| Referenced paths must exist | `refs_exist` (`pattern` xor `json_keys`, `suffixes`, `template`, `glob`) |
| Match inside balanced `{...}` blocks | `block` (`open`, `when`, `require`, `forbid`) |
| Declared symbols must be used somewhere | `unused_symbols` (`declare`, `corpus`, `uses`) |
| One set must cover another | `set_covered` (`pattern`, `in_files`, `in_pattern`) |
| JSX structure | `element` (selection + one of `pattern`/`distinct`/`compare`/`child_values`) |
| Text/background WCAG contrast | `contrast` (`units = "jsx"` or `"variants"`) |
| CSS token constraints | `css_length`, `css_line_height`, `css_scale`, `css_contrast`, `css_refs` |

File guards work on any check: `only_if = '...'` runs only on matching files,
`unless = '...'` skips them. One rule, one reason; use `fix` for remediation.

## Silence

`sai-ignore: <id>` on the same or previous line silences one `forbid` finding.
It does not apply to `require` or `max_lines`; fix or narrow those instead.

## Test

- `sai rule add` reports current violations: fix them or narrow the globs.
- `sai check --json <path>` is the machine contract: `rule`, `severity`, `path`,
  1-based `line`/`column`, `message`, `fix`, `snippet`.
- `sai context <file>` shows the rules and guides that apply before editing.
- Add a scenario to `crates/rules/tests/` when the rule is subtle; assert both a
  hit and a clean case.
- Exit codes: 0 clean, 1 errors, 2 config error. `--strict` fails on warns.
- Start new rules as `severity = "warn"`, promote to `error` once clean.
