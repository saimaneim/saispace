# saispace in Cursor

```sh
sai setup cursor   # connect the saispace MCP server (~/.cursor/mcp.json)
sai setup rules    # inside the repository: creates .cursor/rules/saispace.mdc
```

Cursor has no global rules file, so `sai setup rules`, run inside a git repository, writes `.cursor/rules/saispace.mdc` at its root with `alwaysApply: true` and the workflow from [`../agents/workflow.md`](../agents/workflow.md). Outside a repository it only explains how. Paste your global rules by hand in Settings > Rules.

A `saispace.mdc` that saispace did not write is left as is.

To remove it: `sai setup rules --uninstall` from the repository (deletes the `.mdc` only when it is saispace's).
