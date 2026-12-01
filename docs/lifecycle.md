# Agent lifecycle

Agents persist lessons as events happen: a user correction maps to a
`preference`; a non-obvious tool or runtime failure maps to a `bugfix` with an
error trigger.

| When | What saispace does |
|---|---|
| Session starts | Injects the memory index, plus lessons tagged for the active host (`env:<host>`). |
| User corrects the agent | Nudges the agent to save a `preference` memory. |
| Tool call matches a trigger | Injects the matching lesson before the retry (once per session). |
| Session ends | Nudges to persist lessons when corrections or repeated errors went unsaved. |

`sai setup claude` installs the Claude Code hooks and `sai setup cursor-hooks`
the Cursor ones (`~/.cursor/hooks.json`); the OpenCode plugin handles the same
lifecycle events in OpenCode. All of them write to the same database, so a
lesson learned in one agent is available in the others.

Cursor has no hook that adds context to a prompt, so its correction nudge is
counted in `sai kpi` but not shown to the agent; lessons still come back after
a tool error or a repeated failure.

## Memory kinds

`decision`, `architecture`, `bugfix`, `pattern`, `config`, `discovery`,
`preference`, `session_summary`, `note`. Preferences, host lessons
(`env:<host>`) and pinned memories are loaded on every session start; bugfixes
wait for their trigger.
