# saispace en Codex

```sh
sai setup codex   # conecta el MCP de saispace (~/.codex/config.toml)
sai setup rules   # tus reglas y el flujo de saispace en ~/.codex/AGENTS.md
```

`sai setup rules` escribe dos bloques con marcas en `$CODEX_HOME/AGENTS.md` (por defecto `~/.codex/AGENTS.md`): tus reglas globales (`saispace:rules`) y el flujo de trabajo (`saispace:workflow`, de [`../agents/workflow.md`](../agents/workflow.md)). El texto fuera de las marcas no se toca y, si el fichero ya tenía texto tuyo, la primera vez se guarda una copia `.bak`.

Para quitarlo: `sai setup rules --uninstall` (solo borra los bloques de saispace).
