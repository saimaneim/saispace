# saispace in Codex

```sh
sai setup codex   # connect the saispace MCP server (~/.codex/config.toml)
sai setup rules   # your rules and the saispace workflow in ~/.codex/AGENTS.md
```

`sai setup rules` writes two marked blocks into `$CODEX_HOME/AGENTS.md` (default `~/.codex/AGENTS.md`): your global rules (`saispace:rules`) and the workflow (`saispace:workflow`, from [`../agents/workflow.md`](../agents/workflow.md)). Text outside the markers is never touched, and if the file already had text of yours a `.bak` copy is saved the first time.

To remove it: `sai setup rules --uninstall` (only deletes the saispace blocks).
