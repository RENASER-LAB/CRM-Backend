# Plan: Menos viajes a la base de datos

Spec: `spec.md`. Un solo agente, un commit por cambio terminado; cada commit baja los topes de
`apps/api/tests/sentencias.rs` a lo que logra (nunca los sube).

## Qué se cambia, por orden de ahorro y de riesgo

1. **Medida** (commit 1): la prueba `sentencias.rs` con el «antes» como tope. Los ayudantes de `http.rs` pasan a
   `tests/comun` para no copiarlos.
2. **Roles base solo al pedir roles, en una sola transacción** (usuarios). El puerto `RolesEmpresa` deja de tener
   `asegurar_base` y `listar_roles` por separado: queda `roles_de(empresa)`, que lee los roles, calcula con una función
   pura cuáles de [`ROLES_BASE`] faltan y, solo si falta alguno, los inserta y vuelve a leer, todo en la misma
   transacción. Los casos de uso `listar`, `ver`, `agregar`, `cambiar_rol`, `suspender` y `activar` ya no llaman a
   `asegurar_base`.
3. **Membresías de la persona en un solo viaje** (usuarios, migración 0004): la función SQL
   `usuarios.membresias_de(uuid)` fija `app.usuario_id` y devuelve las membresías en un solo viaje, sin `BEGIN`/`COMMIT`
   aparte. Corre con los derechos de quien la llama (`SECURITY INVOKER`): la política `propias` sigue decidiendo qué se
   ve. Documentación: <https://www.postgresql.org/docs/18/xfunc-sql.html> y
   <https://www.postgresql.org/docs/18/functions-admin.html#FUNCTIONS-ADMIN-SET>.
4. **Escribir y leer en una sola sentencia** (usuarios): `cambiar_estado`, `cambiar_rol` y la membresía de `agregar` usan
   `WITH … AS (UPDATE/INSERT … RETURNING …) SELECT …` (<https://www.postgresql.org/docs/18/queries-with.html>).
   `suspender` y `activar` dejan de leer antes: `cambiar_estado` ya es idempotente.
5. **Empresas**: `crear` confirma la zona dentro del `INSERT`; `editar` la confirma dentro del `UPDATE`; admin-plataforma
   no lee la empresa antes de editarla, suspenderla o activarla (la base dice «no existe» o «cambió»).
6. **Spec «después»** (último commit) con la tabla medida.

## Lo que no se toca

Las políticas de seguridad por fila, las claves foráneas, el control de versión y el orden de los permisos
(primero el permiso, después los datos). Nada junta tablas de dos módulos.

## Decisiones que toma el agente y el dueño debe confirmar

Están al final de `spec.md` en «Decisiones por confirmar».
