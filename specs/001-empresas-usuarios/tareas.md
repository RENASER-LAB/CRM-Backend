# 001 · Tareas

Responsable: agente principal. Cada tarea termina con su commit (qué hace, a qué afecta y por qué).

1. [x] Workspace, `kernel` y `plataforma` (configuración, trazas, pool, error HTTP, capas, salud, apagado).
2. [x] Módulo `empresas`: dominio con pruebas, casos de uso con pruebas, migración, repositorio y rutas.
3. [x] Módulo `usuarios`: lo mismo, con roles base y seguridad por fila.
4. [x] `crm-api`: composición, migraciones al arrancar y pruebas de integración HTTP.
5. [x] Pruebas de arquitectura con casos negativos.
6. [x] `scripts/verificar.sh` con PostgreSQL 18 de prueba, `--locked` y E2E; `deploy/local/compose.yaml` con Keycloak.
7. [x] Issue #23: `Correo` de usuarios rechaza los caracteres de control como los de notificaciones y contactos; `apps/api/tests/correo_comun.rs` hace que los tres decidan igual (001-R7). El tipo no sube a `kernel` por ahora.
