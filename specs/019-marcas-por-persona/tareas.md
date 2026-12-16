# 019 · Tareas (cuando #19 y #22 estén en main)

| # | Pieza | Responsable | Termina cuando |
|---|---|---|---|
| T1 | Migración usuarios 0010, dominio `MarcasVisibles`, repos, caso de uso con auditoría y `usuarios_api::marcas_visibles` | implementador A | integración con RLS rota a propósito |
| T2 | Rutas GET y PUT de marcas de una persona, OpenAPI y topes de `sentencias.rs` | implementador A | pruebas HTTP 403, 404 y 422 |
| T3 | Filtro por marca en publicaciones (listar, ver y pedir) | agente principal | pruebas con dobles y HTTP |
| T4 | E2E del criterio 2 | agente principal | `e2e.sh` en 0 |
Antes de tocar lo de usuarios (módulo de la sesión «crm backend») se le avisa: es su módulo y la pieza D es suya por
origen. Chats y seguimiento los filtra ella con `marcas_visibles`.
