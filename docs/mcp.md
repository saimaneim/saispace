# MCP server

`saispace-mcp` speaks MCP over stdio and exposes the same database as the CLI
and the desktop app. It has no network listener and needs no account or API
key.

## Register

```sh
# Claude Code (user scope, available in every project)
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

`sai setup <client>` writes the entry for you (it creates a `.bak` first) for
any client listed in `sai setup --help`; `sai setup manual` prints the JSON
entry for anything else. Restart the agent afterwards.

## Tools

`doctor`, `save_memory`, `search_memory`, `memory_context`, `get_memory`,
`link_memories`, `consolidate_memories`, `delete_memory`, `list_projects`,
`get_project_context` (re-detects the stack), `create_goal`, `update_goal`,
`get_active_plan`, `create_task`, `update_task`, `complete_task`,
`list_secrets`, `request_secret_access`.

Example `save_memory` payload:

```json
{
  "title": "SQLite as single store",
  "content": "CLI, MCP and desktop share one SQLite DB.",
  "kind": "decision",
  "topic_key": "architecture/storage"
}
```

The memory is scoped to the project of the server's working directory, or to
`path` / `project_id` if given; `"global": true` makes it cross-project.

The tool surface is measured: `sai bench` reports its token size and fails CI
when it grows more than 3%.
