# Spec 013 · Tareas

Responsable: agente principal; cada pieza la implementa un implementador en su worktree y la revisan el revisor (otro
modelo) y el verificador independiente.

## Pieza A · Permisos (rama `feature/fase-2-permisos`, desde `main` con el #13)
- [x] A1 `kernel::Permiso` (enum y códigos) y `Actor::puede`, con sus pruebas (aviso previo: kernel es compartido).
- [x] A2 Migración de `usuarios`: `permisos` (catálogo), `rol_permisos`, `roles.version`, permisos iniciales de las
      empresas existentes y `membresias_de` que devuelve los permisos en un viaje.
- [x] A3 `AsegurarRolesBase` crea también los permisos iniciales.
- [x] A4 Casos de uso de empresas y usuarios con `Actor::puede`; `ROL_ADMINISTRADOR` solo protege su rol.
- [x] A5 Rutas `GET /v1/permisos`, `GET` y `PUT …/roles/{r}/permisos` (CQRS), topes en `sentencias.rs`.
- [x] A6 Pruebas de integración y E2E; escenarios 013-R1 a R4 nombrados.

Pendiente de la pieza A: las rutas nuevas (`GET /v1/permisos` y `GET`/`PUT /v1/empresas/{e}/roles/{r}/permisos`) todavía no
están en `docs/api/openapi.json`, que no existe en esta rama; se suman cuando entre el PR #9 (contrato OpenAPI y ZAP).

## Pieza C · Auditoría (rama `feature/fase-2-auditoria`, desde A1; implementador de la pieza C)
- [x] C1 `kernel::EventoAuditoria` y compañía (`shared/kernel/src/auditoria.rs`), con sus pruebas; firma entregada al agente
      de publicaciones antes del commit.
- [x] C2 `plataforma`: id del pedido (variable de tarea y middleware), `bd::fijar_empresa` y las sentencias comunes de
      auditoría (insertar y leer), con sus pruebas.
- [x] C3 Migraciones reservadas: empresas 0004 y usuarios 0006 (`<esquema>.auditoria`, seguridad por fila, `INSERT` y
      `SELECT`).
- [x] C4 Empresas: puertos de escritura con `Autor`, cambio y fila en la misma transacción, `RegistrarAuditoria` y
      `ConsultaAuditoria`, con pruebas (doble en memoria y diferencias).
- [x] C5 Usuarios: lo mismo para agregar, cambiar rol, suspender y activar.
- [x] C6 `apps/api`: `Unidas`, `ServicioAuditoria` y `GET /v1/empresas/{e}/auditoria` (CQRS), con pruebas.
- [x] C7 Integración, seguridad demostrada fallando (013-R9 a R11) y topes de `sentencias.rs` con el número exacto.
- [x] C8 E2E y cierre (`verificar.sh` y `e2e.sh` en 0).
- [x] C9 Juntar con A: cambiar los permisos de un rol también se audita (`cambiar_permisos`, D3), la ruta de auditoría
      usa los permisos reales (`auditoria:ver`), E2E con Rosa (Administrador por Keycloak) y topes de `sentencias.rs`
      sumados (solo cambia el `PUT` de permisos, 7 → 8).

## Pieza B · Invitaciones (rama `feature/invitaciones`, desde `main`; implementador de la pieza B)
- [x] B1 Dominio: `Invitacion`, estados, acceso, vigencia (7 días) y quién puede aceptar, con sus pruebas.
- [x] B2 Aplicación: puertos y casos de uso (invitar, reenviar, anular, aceptar, pendientes), con dobles.
- [x] B3 Migración 0015 y adaptador de PostgreSQL (escritura y lectura), auditoría en la misma transacción.
- [x] B4 Cliente de la API de administración de Keycloak (`oauth2` + `reqwest`), con servidor de mentira.
- [x] B5 `Aviso::InvitacionAPersona` y su plantilla en notificaciones.
- [x] B6 Rutas HTTP y correo verificado de la sesión (`CorreoVerificadoActual`).
- [x] B7 Composición en `apps/api`, configuración, contrato OpenAPI y topes de `sentencias.rs`.
- [x] B8 Realm de prueba (`crm-invitaciones`), E2E con Keycloak y Mailpit, pruebas de seguridad demostradas fallando.

- [x] B9 Revisión: la regla del Administrador (013-R13, issue #45) con una sola función de regla, los topes de correo (013-R14), la
      vista con el `es_sistema` real, el token del enlace en el fragmento (`#token=`) y los comentarios que faltaban.

- [x] B10 Segunda revisión: reenviar una invitación de Administrador exige la `Facultad` (013-R13); aceptar exige el hash del token
      en el mismo `UPDATE`; una sola manera de reconocer al Administrador (`es_rol_administrador`); nadie actúa sobre sí mismo y
      la empresa no se queda sin Administrador activo, con candado por empresa (013-R15); al dejar de serlo se anulan sus
      invitaciones de Administrador (013-R16). Cada regla con su prueba de integración vista fallando.

## Pieza D · Marcas por persona
Se detalla al empezar.
