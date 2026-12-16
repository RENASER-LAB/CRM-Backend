# Spec 022 · Tareas

Responsable de toda la pieza: el implementador de «registro-landing» (un solo agente). Un commit por tarea terminada.

- [x] T1 `kernel`: `CampanaId`, `LeadId` y `PreguntaId` (avisado a la otra sesión; se fusiona aparte).
- [ ] T2 Spec, plan y tareas (este directorio).
- [ ] T3 `contactos`: migración 0004, `RegistrarAceptacionDeLanding` (api, dominio, aplicación, salida) y sus pruebas.
- [ ] T4 `seguimiento-api` y `seguimiento-domain`: tipos del registro y su validación, con pruebas unitarias.
- [ ] T5 `seguimiento-application`: puertos, caso de uso y dobles; pruebas de aplicación.
- [ ] T6 `seguimiento-outbound`: migración 0006, `registrar` en PostgreSQL y el adaptador sobre `contactos-api`.
- [ ] T7 `apps/api/tests/registro_landing.rs`: integración, concurrencia, seguridad y aceptación.
- [ ] T8 Interesados: reglas puras (`interes.rs`) y puerto `EncolarInteres` con su doble.
- [ ] T9 `PROGRESO.md`, `funcionalidades.json`, `main` al día, `verificar.sh` y `e2e.sh` en 0, rama subida.
