# Spec 026 · Tareas

Responsable de toda la pieza: el implementador «canales-api» (un solo agente). Un commit por cada tarea terminada.

- [x] T1 Spec, plan y tareas (este directorio).
- [x] T2 `kernel::CanalId`: ya existe (chats); nada que hacer.
- [x] T3 Migración `0003_canales_de_redes.sql` y las líneas que mantienen `canales.marca_id` (026-A1).
- [x] T4 `conversaciones-api`: `ConsultaCanales`, `CanalPublico`, `Plataforma`, `EstadoCanal` y su adaptador (026-A13, A14).
- [x] T5 Dominio y aplicación de la administración de canales, con dobles (026-A2 a A10, A12).
- [x] T6 Adaptador de PostgreSQL de canales, con auditoría y versión.
- [x] T7 Rutas HTTP, composición en `apps/api`, contrato OpenAPI y CQRS al día.
- [x] T8 Integración, aceptación y seguridad demostrada fallando (026-A15 a A17), topes de `sentencias.rs`.
- [x] T9 Sección del E2E; rama al día con `main`; `verificar.sh` y `e2e.sh` en 0; subida.
- [x] T10 `EncolarPlantilla` (D8 a D14): API, dominio, aplicación, migración `0004`, adaptador, contrato y pruebas (026-A18 a A24).
- [x] T11 Issue #28: un teléfono, `client_id` o cuenta que ya es de otra empresa no se le cuenta al Administrador (`alta_no_disponible`); admin-plataforma recibe `ya_existe_en_otra_empresa`; la misma empresa sigue en `ya_existe` (026-A26).
