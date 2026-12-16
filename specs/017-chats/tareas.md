# Spec 017 · Tareas

Responsable de toda la pieza: el implementador de la fase 3, pieza 2 (un solo agente). La revisan el revisor (otro modelo) y el
verificador independiente. Un commit por cada tarea terminada.

- [x] T1 Spec, plan y tareas (este directorio).
- [x] T2 `kernel`: `ConversacionId`, `MensajeId`, `CanalId` y `Permiso::ChatsVer` y `Permiso::ChatsAtender` (al final, después de los de
      contactos), con sus pruebas.
- [x] T3 `usuarios`: `permisos_iniciales` con los permisos de chats y la migración `0008_permisos_de_chats.sql`; las pruebas de la 0005, de la 0007 y del
      catálogo se ponen al día.
- [x] T4 `conversaciones-api` y `conversaciones-domain`, con sus pruebas unitarias.
- [x] T5 `conversaciones-application`: puertos, comandos, consultas y bot, con dobles y `tests/casos.rs`.
- [x] T6 `conversaciones-outbound`: migración `0001_conversaciones.sql`, escritura, lectura, cola de salida y auditoría en PostgreSQL.
- [x] T7 Identidad: `ROL_BOT`, `ResolverBot`, `exigir_bot` y el cliente `bot-whatsapp` del realm de prueba.
- [x] T8 `conversaciones-inbound` y composición en `apps/api` (rutas del equipo y del bot, auditoría unida).
- [x] T9 Integración: `apps/api/tests/chats.rs` (A1 a A26) y topes de `sentencias.rs`.
- [x] T10 `architecture-tests`: `conversaciones` en `MODULOS_CQRS` y en el conteo de crates.
- [x] T11 Seguridad demostrada fallando: `apps/api/tests/chats_seguridad.rs` (A25, A27, A28, A29, A30, A33).
- [x] T12 E2E: sección «Chats» de `scripts/e2e.sh`.
- [x] T13 `PROGRESO.md`, `funcionalidades.json`, rama al día con `main` y la base, `verificar.sh` y `e2e.sh` en 0.
