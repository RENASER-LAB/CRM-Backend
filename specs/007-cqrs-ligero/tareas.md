# Tareas: CQRS ligero

Responsable: agente implementador (una sola persona). Cada tarea termina con su commit.

- [x] T1 Spec, plan y tareas.
- [x] T2 Empresas: comandos y consultas en application, outbound, inbound y `apps/api`; pruebas actualizadas.
- [x] T3 Usuarios: lo mismo.
- [x] T4 Prueba de arquitectura de consultas, con su caso negativo.
- [x] T5 `AGENTS.md` apunta a la regla; `scripts/verificar.sh` y `scripts/e2e.sh` en 0.
- [x] T6 Roles base al crear la empresa (decorador en `apps/api`, `AsegurarRolesBase`), `GET …/roles` puro y
  sin excepciones en la regla.
- [x] T7 Arreglos del revisor: `use …::*`, más SQL, literal `'"'`, `cqrs.rs`, una sola fila por módulo y alias de `apps/api`.
- [x] T8 Trabajo en segundo plano que completa los roles base (por las API de empresas y usuarios, sin leer tablas ajenas; `CRM_ROLES_BASE_INTERVALO_MS`, apagado ordenado).
- [x] T9 ARCH-04: sin migraciones ni funciones SQL que lean tablas ajenas; `ConsultaEmpresas::ids`; el trabajo corre por las API.
