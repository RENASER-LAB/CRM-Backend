# Tareas: Contrato OpenAPI, Swagger y escáner ZAP

Responsable de todas: implementador (una sola pieza, un solo agente). Cada tarea termina con su commit.

- [x] T1 Spec y `docs/api/openapi.json` (requisito 1).
- [x] T2 `GET /openapi.json` en `apps/api` y `apps/api/tests/contrato.rs` (requisitos 2 y 3).
- [x] T3 Servicio `swagger-ui` en `deploy/local/compose.yaml` y la línea de `AGENTS.md` (requisito 4).
- [x] T4 `scripts/seguridad.sh` y su llamada desde `scripts/e2e.sh` (requisitos 5 y 6).
- [x] T5 Issue #8: `X-Content-Type-Options: nosniff` en toda respuesta (`platform/src/http.rs`, `platform/tests/nosniff.rs`, sección del E2E; requisito 7).
