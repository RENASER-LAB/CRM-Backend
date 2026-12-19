# 020 · Tareas

Arrancan cuando el dueño apruebe el plan y contactos y seguimiento estén en main. Cada tarea es una pieza completa
(código y pruebas) con un solo responsable. Hasta 3 implementadores a la vez. Los commits se hacen con índice propio y
solo con archivos (lección de los incidentes I-002 e I-003 de la spec 012).

| # | Pieza | Responsable | Depende de | Termina cuando |
|---|---|---|---|---|
| T0 | Esqueletos de `ventas` y `eventos` en el workspace; los permisos los pide la sesión «crm backend» en su enum | agente principal | aprobación | `verificar.sh --rapido` en 0 |
| T1 | `ventas-domain`: total, pagado, saldo, estado del cobro, etapa de cobranza, excepciones y transiciones (las 7 reglas del frontend) | implementador A | T0 | unitarias con los casos del frontend |
| T2 | `eventos-domain`: código de entrada, check-in, cupos libres, lista de espera con oferta de 12 h y recordatorios iniciales | implementador B | T0 | unitarias, cada regla con su caso que falla |
| T3 | `ventas`: migraciones (6 tablas + auditoría), repos y casos de uso (pedidos, enlaces, pagos con captura, revisión, reembolso con aprobación) | implementador A | T1 | integración con RLS rota a propósito |
| T4 | `eventos`: migraciones (6 tablas + auditoría), repos y casos de uso (crear evento, inscribir, check-in, lista de espera, recordatorios programados) | implementador B | T2, T3 | integración con RLS rota a propósito |
| T5 | «Pago aprobado confirma la inscripción» en la misma transacción, y el trabajo supervisado que vence las ofertas | implementador C | T3, T4 | pruebas de los dos caminos |
| T6 | Rutas HTTP de las tres pantallas, OpenAPI, topes de `sentencias.rs` y conexión en `apps/api` | implementador C | T5 | pruebas HTTP con 403 y 404 |
| T7 | E2E de los flujos de la spec | agente principal | T6 | `e2e.sh` en 0 |
Después: revisor (otro modelo), verificador, registros y PR.

**Agentes y worktrees (incidente I-001 de esta tarea):** el aislamiento sigue al worktree ACTUAL de la sesión. Un agente
solo puede trabajar en el worktree donde está la sesión. Regla: con agentes activos, la sesión no cambia de worktree; para
trabajar en otra pieza se espera a que terminen (o se lanzan todos los de una pieza y se queda ahí). Para avanzar varias
piezas a la vez, se las trata en orden, una tanda por worktree.

**Regla de tablas (dueño, 2026-12-16):** mandan las tablas del diseño (`docs/bd`), todo conectado con claves foráneas reales, sin
huecos y bien normalizado; no se crean más. Esta fase usa solo sus 12 tablas y las dos auditorías. Antes del PR se comparan las
dos bases (la del diseño y la de las migraciones) tabla por tabla, columna por columna y relación por relación.

**Commits seguidos (apagón del 2026-12-16):** el corte dejó 44 archivos de esta fase sin commitear. No se perdió ninguno, pero pudo
pasar. Cada agente comitea una pieza apenas compila y pasa sus pruebas, y lo que se rompe a propósito se restaura antes de seguir.
