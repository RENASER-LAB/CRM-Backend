# Plan: CQRS ligero en empresas y usuarios

Spec: `spec.md`. Un solo agente, un commit por pieza terminada. Los topes de `apps/api/tests/sentencias.rs` no suben.

1. **Spec, plan y tareas** (commit 1).
2. **Empresas** (commit 2): puertos y casos de uso partidos en `application`; `EscrituraEmpresasPg` y `LecturaEmpresasPg`
   en `outbound`; handlers `comandos.rs` y `consultas.rs` en `inbound`; dobles y pruebas de casos de uso actualizados;
   `apps/api` arma los dos servicios.
3. **Usuarios** (commit 3): lo mismo. `LeerRoles::roles_de` conserva la creación de los roles base (decisión 1 de la spec).
4. **Prueba de arquitectura** (commit 4): `architecture-tests` revisa todo archivo `consultas.rs` o `lectura.rs` de cada
   módulo con funciones puras de `std`, con casos negativos y la lista de excepciones.
5. **Reglas y mapa** (commit 5): `AGENTS.md` apunta a la sección 8 de `arquitectura.md` (archivo local, no versionado).

## Lo que no se toca

Las rutas y respuestas HTTP, las migraciones, la seguridad por fila, el control de versión, `identidad` y el SQL de
cada operación (mismos viajes a la base).
