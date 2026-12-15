# Tareas: Login con Keycloak y permisos

Responsable: agente principal. Cada tarea termina con su commit.

- [x] T1 `Actor` en `kernel` con sus reglas de permiso y pruebas (FR-004 a FR-006, FR-011 a FR-013).
- [x] T2 Usuarios: `ConsultaPersonas` en su API, política de solo lectura `propias` (no una función: `FORCE` frena
      también al dueño) y su implementación.
- [x] T3 Módulo `identidad`: dominio (enlace solo con correo verificado), caso de uso `ResolverActor` con dobles,
      migración de `identidades`, introspección con `oauth2` y caché, middleware (FR-001 a FR-003, FR-007 a
      FR-010).
- [x] T4 Permisos en los casos de uso de empresas y usuarios, y rutas que piden el actor.
- [x] T5 `crm-api`: configuración de Keycloak, middleware montado, pruebas de integración con Keycloak de mentira.
- [x] T6 Realm de desarrollo y Keycloak en el E2E con cuentas reales. El CI corre `scripts/e2e.sh` (workflow del PR #2):
      queda con Keycloak al rebasar sobre `main`.
