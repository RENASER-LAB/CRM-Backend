# Spec 017 · Tareas

> **Retirado el 2026-12-17 (el chatbot va aparte, decisión del dueño del 2026-12-16):** todo lo que este documento dice de las tareas T5 (parte del bot), T7, T8 (rutas del bot) y T14 (cuenta del bot por número). Ya no existe; ver «Retirado el 2026-12-17» en `spec.md`. Se conserva como historia. Los nombres que quedan: `RecibirMensajes`/`ServicioMensajeria` (recepción interna, sin ruta HTTP) y la migración `0006_sin_chatbot.sql`.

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
- [x] T14 Cuenta del bot por número (D5 nueva): `conversaciones.linea_del_cliente(client_id)` y el `client_id` de cada línea; la empresa
  y la línea salen del token, no de la ruta (017-A37, 017-A38, 017-A42).
- [x] T15 Permiso `chats:administrar` (solo el Administrador; usuarios 0008 también para las empresas que ya existen) y la
  consulta pública `usuarios_api::ConsultaPersonas::con_permiso` (rama `feature/usuarios-con-permiso`, de la que se junta aquí).
- [x] T16 Marcar leído (`…/leido`), reenviar un mensaje fallido (`…/mensajes/{m}/reenviar`) y `GET …/asesores` con `con_permiso`
  (017-A39 a A41).
- [x] T17 Administración en dominio, aplicación y adaptador (`administracion.rs` en cada capa), con auditoría y versión.
- [x] T18 Rutas `POST`/`PATCH` de `lineas`, `plantillas` y `respuestas-rapidas` en `conversaciones-inbound` y su composición en
  `apps/api` (017-A34 a A36: `apps/api/tests/chats_administracion.rs`; topes en `sentencias.rs`; sección «Chats» del E2E).
- [x] T19 Seguridad nueva demostrada fallando (017-A35 y A34): sin `chats:administrar` el caso de uso deja pasar a Ana; el 404 de otra
  empresa se vuelve 403; un responsable que no atiende se acepta. Cada ruptura se vio caer y se restauró.
- [x] T21 Hallazgos del revisor, decisiones del dueño del 2026-12-16 (D11 y D12): el `client_id` de un número y el `estado_meta` de una
  plantilla son solo de admin-plataforma (403 al Administrador); editar una plantilla la devuelve a `pendiente` (017-A43 a A45).
- [x] T22 Hallazgos técnicos: `id_externo` único por número con la migración `0002` (D13, 017-A46); un id de otro chat no es duplicado
  (017-A47); salida y mensaje se bloquean en el mismo orden contra el 40P01 (017-A48); reenviar vuelve a comprobar el chat y la plantilla
  (017-A49); la conversión `EstadoEntrega` ↔ `Entrega` en un solo lugar (`application/src/entrega.rs`).
- [x] T20 Rama al día (`main`, `feature/fase-3-contactos`, `feature/usuarios-con-permiso`), `verificar.sh` y `e2e.sh` en 0, y subida.
- [x] T23 Issue #28 (D16): el teléfono repetido de otra empresa es 409 `alta_no_disponible` para el Administrador y `ya_existe_en_otra_empresa` para admin-plataforma, sin lecturas que salten la seguridad por fila (017-A50).

## Incidencia #105 · dos lectores de la cola de Chats

El agente principal lleva el arreglo en `fix/105-concurrencia-chats`. A48 exige que arrendar, confirmar y reenviar
puedan coincidir. Se comprueba también que un arriendo agotado y bloqueado no impida cerrar los demás ni entregar
el pendiente, y que se recoja en la siguiente lectura. Se ejecutan `cargo test --locked -p crm-api --test chats_salida`
con PostgreSQL 18, la verificación del arnés y el E2E local.
