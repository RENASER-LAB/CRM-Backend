# Spec 026 · Plan

- **Migración** `modules/conversaciones/outbound/migrations/0003_canales_de_redes.sql`: columnas, clave foránea de la marca,
  copia de lo existente, `NO FORCE`/`FORCE` solo mientras rellena y `GRANT UPDATE` por columna.
- **`conversaciones-api`:** `ConsultaCanales`, `CanalPublico`, `Plataforma`, `EstadoCanal`. La implementa `LecturaChatsPg` (un
  `SELECT` fijado a la empresa) y la conecta `apps/api`.
- **`conversaciones-domain`:** `RedSocial` (facebook, instagram, tiktok), `EstadoDeCanal`, `NombreDeCanal`, `IdExternoDeCanal`,
  `NuevoCanal` y `CambiosCanal` (editar es parcial, `marca` distingue «no vino» de «vino vacío»).
- **`conversaciones-application`:** `CanalVista`; `AdministrarChats::crear_canal` y `editar_canal`; `ConsultasChats::canales`
  (con `chats:administrar`); puertos `GuardarCanal` y `LeerCanales`.
- **`conversaciones-outbound`:** `canales.rs` (escritura con auditoría y versión) y la lectura de la lista; las líneas mantienen
  `canales.marca_id`.
- **`conversaciones-inbound`:** `GET`/`POST …/canales` y `PATCH …/canales/{c}`; DTO propios (ARCH-03).
- **Contrato** en `docs/api/openapi.json`. **Pruebas:** dominio, casos de uso con dobles, integración HTTP
  (`apps/api/tests/canales.rs`), seguridad, topes en `sentencias.rs` y sección del E2E.
- Documentación consultada: PostgreSQL (`ALTER TABLE … ADD COLUMN`, claves foráneas compuestas, `GRANT … (columnas)`),
  https://www.postgresql.org/docs/18/ddl-alter.html y https://www.postgresql.org/docs/18/sql-grant.html.
