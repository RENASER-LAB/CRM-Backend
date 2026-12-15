# Spec 018 · Tareas

Responsable de toda la pieza: el implementador de la fase 4 (un solo agente). La revisan el revisor (otro modelo) y el
verificador independiente. Un commit por cada tarea terminada.

- [x] T1 Spec, plan y tareas (este directorio).
- [ ] T2 `kernel`: `seguimiento:ver`, `seguimiento:manejar` y `seguimiento:ver_todo` al final del catálogo, con sus pruebas.
- [ ] T3 `usuarios`: `permisos_iniciales` con los permisos de seguimiento y la migración `0009_permisos_de_seguimiento.sql`; las
      pruebas de los permisos iniciales y el catálogo se ponen al día.
- [ ] T4 `seguimiento-domain` (etapas, motivo, interacción, cadencia, estado de atención y orden) y `seguimiento-api`, con pruebas
      unitarias.
- [ ] T5 `seguimiento-application`: puertos, comandos y consultas, con dobles en memoria y `tests/casos.rs`.
- [ ] T6 `seguimiento-outbound`: migraciones `0001_seguimiento.sql` y `0002_auditoria.sql`, escritura y lectura en PostgreSQL,
      reloj, empresas y contactos por sus API.
- [ ] T7 `seguimiento-inbound` y composición en `apps/api`; `apps/api/tests/seguimiento.rs`.
- [ ] T8 `architecture-tests`: `seguimiento` en `MODULOS_CQRS` y en el conteo de crates.
- [ ] T9 Pruebas de seguridad demostradas fallando (RLS, `GRANT`, 401/403/404, alcance, 409 de versión, entradas hostiles).
- [ ] T10 Topes de viajes en `sentencias.rs` con el número medido.
- [ ] T11 E2E: sección «Seguimiento» de `scripts/e2e.sh`.
- [ ] T12 `PROGRESO.md`, `funcionalidades.json`, rama al día con `main` y la base, `verificar.sh` y `e2e.sh` en 0.
