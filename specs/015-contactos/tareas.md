# Spec 015 · Tareas

Responsable de toda la pieza: el implementador de la fase 3 (un solo agente). La revisan el revisor (otro modelo) y el
verificador independiente. Un commit por cada tarea terminada.

- [x] T1 Spec, plan y tareas (este directorio).
- [x] T2 `kernel`: `ContactoId`, `Permiso::ContactosVer` y `Permiso::ContactosManejar`, con sus pruebas.
- [x] T3 `usuarios`: `permisos_iniciales` con los permisos de contactos y la migración `0007_permisos_de_contactos.sql`;
      las pruebas de la 0005 y del catálogo se ponen al día.
- [x] T4 `contactos-api` y `contactos-domain`, con sus pruebas unitarias.
- [x] T5 `contactos-application`: puertos, comandos y consultas, con dobles y `tests/casos.rs`.
- [x] T6 `contactos-outbound`: migración `0001_contactos.sql`, escritura y lectura en PostgreSQL.
- [x] T7 `contactos-inbound` y composición en `apps/api`; `apps/api/tests/contactos.rs` y topes en `sentencias.rs`.
- [x] T8 `architecture-tests`: `contactos` en `MODULOS_CQRS` y en el conteo de crates.
- [x] T9 Pruebas de seguridad demostradas fallando (RLS, `GRANT`, 403/404/401 y SQL hostil).
- [x] T10 E2E: sección «Contactos» de `scripts/e2e.sh`.
- [x] T11 Auditoría: `contactos.auditoria` y los puertos con `Autor` (cuando la pieza C esté integrada).
- [x] T12 `PROGRESO.md`, `funcionalidades.json`, rama al día con `main` y la base, `verificar.sh` y `e2e.sh` en 0.

## Decisiones del 2026-12-16
- [ ] T13 Spec con las decisiones del dueño; `docs/bd/modelo.txt` al día.
- [ ] T14 Documento por tipo (dominio y CHECK en la base, migración 0002).
- [ ] T15 Identidades editables: agregar y quitar, con versión, auditoría y `DELETE` solo sobre `contacto_identidades`.
- [ ] T16 `contactos-api`: `resumenes` por lotes, con tope y una sola sentencia.
- [ ] T17 Al día con `main`, `verificar.sh` y `e2e.sh` en 0 y push.
