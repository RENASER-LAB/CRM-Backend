# Spec 026 · Tareas

Responsable de toda la pieza: el implementador «canales-api» (un solo agente). Un commit por cada tarea terminada.

- [x] T1 Spec, plan y tareas (este directorio).
- [x] T2 `kernel::CanalId`: ya existe (chats); nada que hacer.
- [x] T3 Migración `0003_canales_de_redes.sql` y las líneas que mantienen `canales.marca_id` (026-A1).
- [ ] T4 `conversaciones-api`: `ConsultaCanales`, `CanalPublico`, `Plataforma`, `EstadoCanal` y su adaptador (026-A13, A14).
- [ ] T5 Dominio y aplicación de la administración de canales, con dobles (026-A2 a A10, A12).
- [ ] T6 Adaptador de PostgreSQL de canales, con auditoría y versión.
- [ ] T7 Rutas HTTP, composición en `apps/api`, contrato OpenAPI y CQRS al día.
- [ ] T8 Integración, aceptación y seguridad demostrada fallando (026-A15 a A17), topes de `sentencias.rs`.
- [ ] T9 Sección del E2E; rama al día con `main`; `verificar.sh` y `e2e.sh` en 0; subida.
