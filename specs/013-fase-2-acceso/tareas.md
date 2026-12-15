# Spec 013 · Tareas

Responsable: agente principal; cada pieza la implementa un implementador en su worktree y la revisan el revisor (otro
modelo) y el verificador independiente.

## Pieza A · Permisos (rama `feature/fase-2-permisos`, desde `main` con el #13)
- [x] A1 `kernel::Permiso` (enum y códigos) y `Actor::puede`, con sus pruebas (aviso previo: kernel es compartido).
- [x] A2 Migración de `usuarios`: `permisos` (catálogo), `rol_permisos`, `roles.version`, permisos iniciales de las
      empresas existentes y `membresias_de` que devuelve los permisos en un viaje.
- [x] A3 `AsegurarRolesBase` crea también los permisos iniciales.
- [ ] A4 Casos de uso de empresas y usuarios con `Actor::puede`; `ROL_ADMINISTRADOR` solo protege su rol.
- [ ] A5 Rutas `GET /v1/permisos`, `GET` y `PUT …/roles/{r}/permisos` (CQRS), topes en `sentencias.rs`.
- [ ] A6 Pruebas de integración y E2E; escenarios 013-R1 a R4 nombrados.

## Pieza B · Invitaciones · Pieza C · Auditoría · Pieza D · Marcas por persona
Se detallan al empezar cada una.
