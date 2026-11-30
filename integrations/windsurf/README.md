# saispace in Windsurf

```sh
sai setup windsurf   # connect the saispace MCP server
sai setup rules      # your rules and the saispace workflow in the global rules
```

`sai setup rules` writes two marked blocks into `~/.codeium/windsurf/memories/global_rules.md`: your global rules (`saispace:rules`) and the workflow (`saispace:workflow`, from [`../agents/workflow.md`](../agents/workflow.md)). Text outside the markers is never touched, and if the file already had text of yours a `.bak` copy is saved the first time.

To remove it: `sai setup rules --uninstall` (only deletes the saispace blocks).
