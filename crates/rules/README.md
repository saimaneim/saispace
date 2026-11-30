# saispace-rules

saispace's verifiable rules engine. Each rule is a TOML file under
`.agents/checks/<id>.toml` (or legacy `.saispace/rules/`). The engine decides
which rules apply to each file (by globs) and, when the rule defines `check`,
scans line by line for violations.

Used by the CLI: `sai check`, `sai rule add|list|rm` and `sai context <files>`.

## Rule format

```toml
id = "rust-no-unwrap"                 # required: a-z, 0-9 and '-'; must match filename
description = "No .unwrap() in production"  # required: finding message
severity = "error"                    # "error" (default) or "warn"
files = ["crates/*/src/**/*.rs"]      # required: globs relative to repo root
exclude = ["crates/*/src/bin/**"]     # optional
fix = "Propagate the error with ?"    # optional: included in each finding
guide = "Read docs/errors.md"         # optional: guidance text for agents (sai context)

[check]                               # optional when guide is present
kind = "forbid"
pattern = '\.unwrap\(\)'
stop_at = '^\s*#\[cfg\(test\)\]'
```

Unknown fields are rejected. A typo such as `severty = "warn"` is never silently ignored.

## Check kinds

### `forbid`: forbidden regex per line

Scans each line of the file and reports the **first** match per line.
When `stop_at` is set, scanning stops at the first line matching that regex
(useful to skip `#[cfg(test)]`).

Input (`crates/core/src/lib.rs`):

```rust
fn a() {
    let v = x.unwrap();
    let w = y.unwrap(); // sai-ignore: rust-no-unwrap
}
#[cfg(test)]
mod tests { fn t() { q.unwrap(); } }
```

Output (`sai check --json`):

```json
{
  "files_scanned": 1,
  "rules": 1,
  "findings": [
    {
      "rule": "rust-no-unwrap",
      "severity": "error",
      "path": "crates/core/src/lib.rs",
      "line": 2,
      "column": 14,
      "message": "No .unwrap() in production",
      "fix": "Propagate the error with ?",
      "snippet": "let v = x.unwrap();"
    }
  ]
}
```

`line` and `column` are 1-based. `column` counts bytes, not characters.
`snippet` is the trimmed line, capped at 160 characters.

#### `forbid` options

| Field | Effect |
| --- | --- |
| `multiline = true` | Runs the regex over the entire text (can cross lines). Reports on the match start line. `'\A'` forbids an entire file. |
| `unless_line` | Skips matches whose line matches this regex. |
| `except` | Discards matches whose matched text itself matches this regex. |
| `within` | Searches only inside spans matched by this regex (group 1 if present, else full match), e.g. scoping to a `<DialogTitle>` `className`. |
| `unless_span` | With `within`: skips the span if the full `within` match (not just group 1) matches this regex. Useful for exemptions on the same element. |
| `unless_before` + `before_chars` | Skips a match if this regex matches within the preceding `before_chars` bytes (80 by default), e.g. an enclosing `Object.entries(` call. |

```toml
[check]
kind = "forbid"
within = '''<DialogTitle\b(?:[^>"']|"[^"]*"|'[^']*')*?className\s*=\s*("[^"]*"|\{[^}]*\})'''
pattern = '''(?:^|[\s"'`{(,])text-[^\s"'`{}(),]*'''
except = '''(?:^|[\s"'`{(,])text-(?:base|lg)$'''
```

`stop_at` and `sai-ignore` also apply with `multiline` and `within`.

### `require`: regex that must appear in the file

Evaluated over the whole file text. Use `(?m)^...` to anchor to line starts.

```toml
id = "license-header"
description = "SPDX header required"
severity = "warn"
files = ["**/*.ts"]

[check]
kind = "require"
pattern = '(?m)^// SPDX-License-Identifier: '
```

If missing, emits **one** finding at line 1, column 1 with the first line as
`snippet`. Empty files also fail.

The pattern can reference the file itself via `{path}`, `{dir}`, `{parent}`,
`{file}`, `{stem}` and `{ext}` (literal-escaped). That lets a file check its
content against its path: `name: {parent}` requires `.agents/skills/bun/SKILL.md`
frontmatter to contain `name: bun`.

### `max_lines`: line-count limit per file

```toml
[check]
kind = "max_lines"
max = 300
```

A 412-line file emits a finding at line 301 with `snippet = "412 lines (max 300)"`.

### `refs_exist`: references that must resolve

Each reference comes from a `pattern` match (group 1, or the whole match if no
group), optionally bounded by `within` spans, or from the keys of a JSON object
(`json_keys = "skills"`, dot-separated path). Fails if the resolved path does
not exist directly or with any of `suffixes`. Only evaluated with `check_tree`
or `check_text_at(Some(root), ..)`.

```toml
[check]
kind = "refs_exist"
pattern = '`(src/[^`]+)`'
suffixes = [".ts", ".tsx"]
```

`template` turns the captured reference into the path to check. Placeholders:
`{0}` full reference, `{1}`.. capture groups, `{name}` named groups, and file
parts: `{path}`, `{dir}`, `{parent}` (enclosing directory), `{file}`, `{stem}`
(filename without extension) and `{ext}`.

```toml
# skills-lock.json: each key under "skills" must have a matching folder
files = ["skills-lock.json"]
[check]
kind = "refs_exist"
json_keys = "skills"
template = ".agents/skills/{0}/SKILL.md"
```

With `glob = true`, the reference is a glob and must match at least one real
repository file (walking respects `.gitignore`). Catches renamed or deleted
paths inside `globs:` of rule files:

```toml
files = [".agents/rules/*.md"]
[check]
kind = "refs_exist"
within = '(?m)^globs:\s*\[([^\]]*)\]'   # bracketed list
pattern = '"([^"]+)"'                     # each quoted glob
glob = true
```

`pattern` and `json_keys` are mutually exclusive: exactly one is required.

### `block`: search inside balanced blocks

Each `open` match starts a block. It ends at the first `end` match after it or,
without `end`, at the matching closing delimiter of `open`'s trailing character
(`{`, `(` or `[`; skips strings, template literals and comments). In blocks
where `when` matches (all blocks if omitted), the body must match `require` and
must not match `forbid`. Findings report on `open` (if `require` is missing) or
on the `forbid` match.

```toml
[check]
kind = "block"
open = 'function\s+\w*Trigger\s*\([\s\S]*?\)\s*(?::[^{]*)?\{'
when = '\wPrimitive\.\w*Trigger\b'      # overlay triggers only
require = 'cursor-pointer'
```

### `unused_symbols`: declared here, used elsewhere

Every symbol declared in the current file (group 1 of `declare`, inside `within`
spans if specified) must be used in some file of `corpus` (globs). Uses are
collected in one pass from the `uses` regexes; each constructs the symbol from
its capture groups (`symbol = "--{1}"`, default `{1}`). With `own_file = true`,
the regex also runs on the declaring file. The corpus is read once per run.

```toml
[check]
kind = "unused_symbols"
declare = '(?m)^\s{2}(--[\w-]+):'
within = '(?s):root \{(.*?)@theme'
corpus = ["src/**/*.{ts,tsx}"]
uses = [
  { pattern = 'var\(\s*(--[\w-]+)' },
  { pattern = 'var\(\s*(--[\w-]+)', own_file = true },
  { pattern = '\b(?:bg|text|border)-([a-z][\w-]*)', symbol = "--{1}" },
]
```

### `set_covered`: one set must cover another

Every value captured by `pattern` in the current file must appear among values
captured by `in_pattern` in the first existing file of `in_files`, excluding
entries in `ignore`. Each value is reported once. If none of `in_files` exists,
nothing is reported.

```toml
files = ["src/lib/scraper/html-extractor.ts"]
[check]
kind = "set_covered"
pattern = '''platform:\s*["']([a-z0-9_-]+)["']'''
in_files = ["src/components/social-helpers.tsx", "src/components/social-dialog.tsx"]
in_pattern = '''id:\s*["']([a-z0-9_-]+)["']'''
ignore = ["github", "discord"]
```

### `element`: JSX/TSX elements (ancestors, children, props)

A lightweight JSX scanner (not a full AST: ignores strings, template literals,
comments, `Foo<Bar>` generics and `a < b` comparisons) records each element's
tag, attributes, children and ancestors. `element` filters elements and,
depending on the assertion field, reports the element itself (line of `<`),
each match inside it, or a mismatch with a relative. Only one assertion is
allowed: `pattern`, `distinct`, `compare` or `child_values`; with none, every
selected element is reported.

Selection (all conditions must hold):

| Field | Effect |
| --- | --- |
| `tag` | Regex over the full tag name (`p\|span` does not match `pre`). |
| `open` / `open_not` | Lists of regexes the opening tag must / must not match. |
| `content` / `content_except` | Regex over inner text; `content_except` applies to its group 1. |
| `ancestor` | `{ tag, open, open_not, nearest, within_chars }`: some ancestor (or only the immediate parent with `nearest`) matches the conditions; `within_chars` bounds how many bytes before the element the ancestor's opening tag may start. |
| `class_conditional` | `false` matches only elements whose `className` is non-conditional (no ternary, `&&`, `\|\|`, `??`, or call with such an argument); `true` matches only conditional ones. |
| `resolve_consts` | Appends the initializer of any `const name = ...;` referenced by an `attr={name}` attribute to the opening tag text so classes stored in variables are inspected too. |

Assertions:

| Field | Effect |
| --- | --- |
| `pattern` (+ `scope`, `except`) | Reports each match. `scope`: `open` (default), `class` (raw `className`/`class` value), `class_strings` (string/template literals and both branches of ternaries/`&&`, reported at the element line) or `content`. |
| `distinct = { pattern, max }` | Reports if group 1 of `pattern` takes more than `max` distinct values in the opening tag. |
| `child_values = { tag, pattern, default, max }` | Direct `tag` children may not have more than `max` distinct values of group 1 of `pattern` (`default` when missing). |
| `compare` | Compares a value on the element against a relative (`to = "parent"` or `"sibling"`, the latter with `related_tag`): `own` and `related` are regexes with group 1 (plus `own_default` / `related_default`); `single` skips elements with multiple own values; `allow[rel_val] = [allowed_own]` and `deny[rel_val] = [denied_own]`. |

```toml
# icon sized to fit the button slot
[check]
kind = "element"
tag = "HugeiconsIcon"
resolve_consts = true

[check.compare]
to = "parent"
own = '\bsize-([\d.]+)'
single = true
related = '(?s)(?:\A<Button\b|render=\{\s*<Button\b).*?\bsize="([a-z-]+)"'

[check.compare.allow]
icon-sm = ["3.5"]
lg = ["4"]
```

An element inside an attribute (`render={<Button />}`) inherits the enclosing
element's ancestors, but does not count as its child.

### `contrast`: WCAG contrast for text and background classes

Computes the WCAG 2 contrast ratio between `text-<color>` and
`bg-<color>`/`from-<color>` classes (supporting `/NN` opacity and `[#hex]`).
Color `<name>` is resolved from CSS custom properties `--color-<name>` or
`--<name>` in `colors` files (following `var()` chains; hex, `hsl()`, `rgb()`).
Non-color utilities (`text-xs`, `bg-transparent`) are ignored. When only one
class is present, `default_fg`/`default_bg` fills in the other. Thresholds are
`min` (4.5), `min_large` (3) and `min_state` (3, for hover, active and
`[&_svg]:` icons). Text counts as large when `large` matches, or `large_size`
with `bold`. Prefixes `focus:`, `disabled:`, `aria-*`, `data-*`, `peer`, `has`,
`in` (configurable via `skip_prefixes`) and `dark:` are skipped.

- `units = "jsx"`: every element with direct text. Classes accumulate from
  ancestors (up to `max_variants` ternary branch combinations) and the worst
  ratio is reported. `skip_open` skips elements (and descendants) whose opening
  tag matches (`aria-hidden`, `sr-only`). `sibling_background` applies a
  background class when a sibling paints the background (e.g. a selection pill).
- `units = "variants"`: every entry of `group` (`variant`) in
  `call(base, { variants: { group: { name: "classes" } } })`, merged with
  `base`. `emphasis` + `min_emphasis` lower the threshold for emphasized controls.

Findings report on the element (or call) and `snippet` includes ratio, minimum
and both classes with their colors: `<p> 2.54:1 (min 4.5:1) | text text-gray-400
(#9ca3af) on bg bg-white (#ffffff)`.

```toml
[check]
kind = "contrast"
units = "jsx"
colors = ["src/app/globals.css", ".agents/checks/tailwind-palette.css"]
default_fg = "#eaedf0"
default_bg = "#0b0c0f"
large = '^text-(?:[2-9]?xl)$'
```

### CSS tokens (`css_length`, `css_line_height`, `css_scale`, `css_contrast`, `css_refs`)

Read `--name: value;` declarations from the scanned file (any block, comments
stripped; last declaration wins) and evaluate `px`, `rem` (16px), `calc()` with
`+ - * /`, and `var()`. Names in `names` omit `--`. Findings point to the
declaration line.

| Kind | Checks |
| --- | --- |
| `css_length` | Matching `names` resolve to >= `min_px`. |
| `css_line_height` | For each token in `names`, `<token><suffix>` resolves to a ratio >= `min_ratio`, skipping sizes >= `skip_from_px`. |
| `css_scale` | Tokens in `names` (minus `exclude`) have distinct resolved values separated by at least `min_step_px` when sorted; unresolved ones are also reported. |
| `css_contrast` | `pairs = [{ fg, bg, min, label }]` over color tokens (alpha composited over background). |
| `css_refs` | Every `var(--x)` inside tokens matching `names` targets a declared token. |

```toml
[check]
kind = "css_scale"
names = '^radius-[a-z0-9]+$'
min_step_px = 2.0
```

### File guards (`only_if` / `unless`)

Rule-level fields (valid for any `check`): `only_if` runs the rule only on files
whose text matches the regex; `unless` skips matching files.

```toml
only_if = '''["']use client["']'''
```

### Guide-only rules (no `check`)

A rule with `guide` and no `check` never emits findings. Use it so
`sai context <file>` surfaces guidance before an agent edits matching files.

## Silencing a finding

`sai-ignore: <id>` on the same line or the preceding line silences that
`forbid` finding. Multiple ids may be separated by commas or spaces:
`// sai-ignore: a, b`. Does not apply to `require` or `max_lines`.

## Multiple rules (no precedence)

Rules have no priority order. Every rule whose globs match a file runs and
reports independently, even on the same line. An `error` rule never hides a
`warn` rule.

`check_tree` sorts findings by `path`, then `line`, then `rule` (id).
`Report::errors()` and `Report::warnings()` tally by severity. The CLI exits
non-zero on errors, and with `--strict` on warnings too.

## Repository walk

`Engine::check_tree(root, only)`:

- Respects `.gitignore` and includes hidden files, except `.git/`.
- `only` restricts to absolute paths (files or directories). Empty = whole tree.
- Reads only files matched by at least one rule.
- Silently skips files larger than 2 MiB and non-UTF-8 files (still counted in `files_scanned`).
- Scans in parallel (rayon).

## Errors (`RulesError`)

| Variant | When |
| --- | --- |
| `Parse { path }` | Malformed TOML, unknown field, invalid `kind` or `severity` |
| `Invalid(id, reason)` | Invalid chars in id, empty `description`, empty `files` or empty glob, missing both `check` and `guide`, empty pattern or `stop_at`, `max = 0`, duplicate id in `Engine::new`, filename mismatch with id, `refs_exist` missing or having both `pattern`/`json_keys`, `element` with more than one assertion, `contrast` missing `colors` and valid defaults |
| `Regex { rule }` / `Glob { rule }` | Pattern or glob fails to compile |
| `DuplicateDefinition` | Two files share the same id (normally caught earlier by filename check) |
| `Duplicate(id)` | `write_rule` without `force` on an existing id |
| `NotFound(id)` | `remove_rule` on a missing or invalid id |
| `Io` / `Serialize` | Disk or TOML serialization failures |

## API

```rust
use saispace_rules::{Engine, find_root, load_rules};

let root = find_root(&std::env::current_dir()?);
let engine = Engine::new(&load_rules(&root)?)?;
let report = engine.check_tree(&root, &[]);
let findings = engine.check_text("src/lib.rs", "fn a() { x.unwrap(); }");
let applicable = engine.rules_for("src/lib.rs");
```

Tests: `cargo test -p saispace-rules`. Real scenarios in `tests/scenarios.rs`;
generic capabilities (templates, blocks, `element`, `contrast`, CSS tokens) in
`tests/capabilities.rs`, and scanners (JSX, expressions, CSS) in `src/` unit tests.
