# saispace en Cursor

```sh
sai setup cursor   # conecta el MCP de saispace (~/.cursor/mcp.json)
sai setup rules    # dentro del repositorio: crea .cursor/rules/saispace.mdc
```

Cursor no tiene un fichero global de reglas, así que `sai setup rules`, ejecutado dentro de un repositorio git, escribe `.cursor/rules/saispace.mdc` en su raíz con `alwaysApply: true` y el flujo de [`../agents/workflow.md`](../agents/workflow.md). Fuera de un repositorio solo indica cómo hacerlo. Tus reglas globales se pegan a mano en Settings > Rules.

Si ya existe un `saispace.mdc` que no escribió saispace, se deja igual.

Para quitarlo: `sai setup rules --uninstall` desde el repositorio (borra el `.mdc` solo si es de saispace).
