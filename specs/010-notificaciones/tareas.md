# Tareas: notificaciones por correo

Responsable: agente implementador (una sola persona). Cada tarea termina con su commit.

- [x] T1 Spec, plan y tareas.
- [ ] T2 `notificaciones-api` y `notificaciones-domain`, con pruebas unitarias.
- [ ] T3 `notificaciones-application`: casos de uso y puertos, con pruebas con dobles.
- [ ] T4 `notificaciones-outbound` PostgreSQL: migración, `EnviosPg` y pruebas de integración.
- [ ] T5 `notificaciones-outbound` SMTP: `lettre`, `ConfigSmtp` y `CorreoSmtp`, con pruebas.
- [ ] T6 `notificaciones-inbound`: `Trabajador` supervisado, con pruebas.
- [ ] T7 Composición en `apps/api`: configuración, decorador de usuarios, trabajador, apagado y viajes.
- [ ] T8 Mailpit local, E2E, regla de arquitectura de `lettre`, `PROGRESO.md` y `funcionalidades.json`.
