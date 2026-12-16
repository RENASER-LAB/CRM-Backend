# 027 · Tareas

| # | Pieza | Responsable | Termina cuando |
|---|---|---|---|
| T1 | Chats, lectura: puerto, adaptador, filtro en SQL (líneas, bandeja, detalle, plantillas) | implementador (filtro-marca) | pruebas con dobles y de integración con RLS |
| T2 | Chats, comandos: marca en `ChatCargado`, `marcar_leido` con filtro | implementador (filtro-marca) | pruebas con dobles y HTTP |
| T3 | Seguimiento, lectura: `marcas_sql!` en las sentencias de lectura | implementador (filtro-marca) | pruebas con dobles y de integración |
| T4 | Seguimiento, comandos: filtro en las escrituras y 404 al crear | implementador (filtro-marca) | pruebas con dobles y HTTP |
| T5 | Topes de `sentencias.rs`, E2E y aceptación | implementador (filtro-marca) | `verificar.sh` y `e2e.sh` en 0 |
