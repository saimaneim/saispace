# Flujo de saispace

- Antes de preguntar o actuar, busca en la memoria del proyecto: `sai memory search "<texto>"` o la herramienta MCP `search_memory`. No pidas al usuario que repita lo que ya está guardado.
- Si un error se repite, busca con la línea exacta del error: `sai memory search "<línea del error>"`.
- Al resolver un error propio, guarda la lección con su causa y la línea exacta como disparador: `sai memory save --kind bugfix --title "<título>" --content "<causa y arreglo>" --trigger "<línea del error>"`.
- Si el usuario te corrige, guárdalo como preferencia: `sai memory save --kind preference --title "<título>" --content "<la regla>"`.
- Guarda decisiones y pendientes que costó descubrir (qué, por qué, dónde) con `sai memory save` o la herramienta MCP `save_memory`. Nunca guardes claves ni logs.
- Antes de dar por terminado un cambio de código, ejecuta `sai check` y corrige lo que falle.
