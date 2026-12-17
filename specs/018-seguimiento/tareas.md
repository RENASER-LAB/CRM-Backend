# Spec 018 · Tareas

Responsable de toda la pieza: el implementador de la fase 4 (un solo agente). La revisan el revisor (otro modelo) y el
verificador independiente. Un commit por cada tarea terminada.

- [x] T1 Spec, plan y tareas (este directorio).
- [x] T2 `kernel`: `seguimiento:ver`, `seguimiento:manejar` y `seguimiento:ver_todo` al final del catálogo, con sus pruebas.
- [x] T3 `usuarios`: `permisos_iniciales` con los permisos de seguimiento y la migración `0009_permisos_de_seguimiento.sql`; las
      pruebas de los permisos iniciales y el catálogo se ponen al día.
- [x] T4 `seguimiento-domain` (etapas, motivo, interacción, cadencia, estado de atención y orden) y `seguimiento-api` (su puerto del bot se retiró el 2026-12-17), con pruebas
      unitarias.
- [x] T5 `seguimiento-application`: puertos, comandos y consultas, con dobles en memoria y `tests/casos.rs`.
- [x] T6 `seguimiento-outbound`: migraciones `0001_seguimiento.sql` y `0002_auditoria.sql`, escritura y lectura en PostgreSQL,
      reloj, empresas y contactos por sus API.
- [x] T7 `seguimiento-inbound` y composición en `apps/api`; `apps/api/tests/seguimiento.rs`.
- [x] T8 `architecture-tests`: `seguimiento` en `MODULOS_CQRS` y en el conteo de crates.
- [x] T9 Pruebas de seguridad demostradas fallando (RLS, `GRANT`, 401/403/404, alcance, 409 de versión, entradas hostiles).
- [x] T10 Topes de viajes en `sentencias.rs` con el número medido.
- [x] T11 E2E: sección «Seguimiento» de `scripts/e2e.sh`.
- [x] T12 `PROGRESO.md`, `funcionalidades.json`, rama al día con `main` y la base, `verificar.sh` y `e2e.sh` en 0.
- [x] T13 Issue #51: migración `0007_claves_foraneas.sql` (marca, canal, publicación, `cambiado_por` y `autor_id`), «crear oportunidad» responde 422
      `marca_id`, pruebas 018-A32 a 018-A37 (`modules/seguimiento/outbound/tests/` y `apps/api/tests/seguimiento.rs`).
