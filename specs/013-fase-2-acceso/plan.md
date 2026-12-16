# Spec 013 · Plan técnico

Se construye pieza por pieza, cada una en su rama y su PR, sobre `main` con CQRS ya fusionado (#13). Las reglas de
`arquitectura.md` (hexagonal, ARCH-01..08, §7 SOLID, §8 CQRS ligero) y las de `AGENTS.md` mandan.

## Pieza A · Permisos (RBAC por permiso, no por nombre de rol)

**Catálogo (013-R1).** Una sola fuente: el enum `kernel::Permiso` con su código de texto (`personas:ver`,
`personas:manejar`, `roles:ver`, `roles:manejar`, `marcas:ver`, `marcas:manejar`, `auditoria:ver`,
`invitaciones:manejar`, `publicaciones:pedir`, `publicaciones:ver`: diez en total; los dos últimos los pidió el dueño el
2026-12-15 para el agente de publicaciones, que los usará). Solo los códigos que usa el código de hoy y de esta fase;
cada fase siguiente suma los suyos (chats, pagos, ia…), con su migración, que también se los da al rol Administrador de
las empresas que ya existen. La tabla `usuarios.permisos` (global, sin seguridad por fila, solo `SELECT` para `crm_app`) se
llena en la migración, y una prueba compara la tabla con el enum para que nunca se separen.

**Permisos por rol (013-R2, R3).** Tabla `usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo)`, clave primaria
de las tres columnas, seguridad por fila `por_empresa` con FORCE, `crm_app` con `SELECT`, `INSERT` y `DELETE` solo sobre
esta tabla (quitar un permiso es borrar su fila; la auditoría de la pieza C deja la huella). `usuarios.roles` suma
`version` para el control de edición. `AsegurarRolesBase` crea los roles y sus permisos iniciales en la misma sentencia
idempotente; una migración completa los de las empresas que ya existen, solo dentro de `usuarios` (ARCH-04). Permisos
iniciales, que reproducen las reglas de hoy:

| Rol | Permisos |
|---|---|
| Administrador | todos (no se pueden cambiar); si un binario anterior lo dejó sin permisos, `AsegurarRolesBase` se los da |
| Gerencia, Marketing, Coordinación de marketing | `personas:ver`, `roles:ver`, `marcas:ver`, `publicaciones:pedir`, `publicaciones:ver` |
| Atención al cliente | `personas:ver`, `roles:ver`, `marcas:ver` |

**Actor (013-R4).** `kernel::Membresia` suma `permisos: Vec<Permiso>`; `usuarios.membresias_de` (función de la 0004) se
reemplaza en una migración nueva para devolverlos en el mismo viaje (los topes de `sentencias.rs` no suben). Las reglas
`manejar_personas` y compañía pasan a `Actor::puede(empresa, Permiso, empresa_activa) -> Acceso`, siempre con
`Acceso::registrar`; ver la empresa sigue pidiendo una membresía activa. `ROL_ADMINISTRADOR` queda solo para proteger
sus permisos.

**Rutas.** `GET /v1/permisos` (cualquier sesión), `GET /v1/empresas/{e}/roles/{r}/permisos` (`roles:ver`),
`PUT /v1/empresas/{e}/roles/{r}/permisos` (`roles:manejar`, con `version`; el rol Administrador da 422
`rol_protegido`). CQRS: los GET son consultas y el PUT es comando.

**Coordinación.** `kernel` y `apps/api` son compartidos: aviso a la sesión del agente de publicaciones antes de tocarlos.
Su `Actor::manejar_marcas` pasa a `puede(…, Permiso::MarcasManejar, …)` cuando las dos ramas estén en `main`.

**Pruebas.** Dominio (cada regla con su camino que falla), casos de uso con dobles, integración contra PostgreSQL
(seguridad por fila de `rol_permisos`, el catálogo igual al enum, el Administrador protegido, quitar `personas:manejar`
a un rol y que pierda el acceso en el siguiente pedido), E2E (un Administrador da `personas:manejar` a Gerencia y Juan
puede agregar personas; se lo quita y vuelve el 403). Las de seguridad, demostradas fallando.

## Piezas B, C y D
Se planean en detalle al empezar cada una, con el mismo formato, sobre lo que quede en `main`.
