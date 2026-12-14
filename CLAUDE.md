@AGENTS.md

## Claude Code
- Los roles de `AGENTS.md` son subagentes de `.claude/agents/`: `explorador`, `implementador`, `revisor` y `verificador`.
- Lleva cada tarea con la skill `arnes-flujo`; `/arnes-estado` y `/arnes-paso` la consultan y la avanzan.
- Las preguntas al dueño van con AskUserQuestion, con la opción recomendada primero.
- Los hooks están en `.claude/settings.json`. Si uno frena o avisa, hazle caso; no lo desactives.
