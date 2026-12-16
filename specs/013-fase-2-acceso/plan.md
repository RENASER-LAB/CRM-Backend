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

## Pieza C · Auditoría

Rama `feature/fase-2-auditoria`, sobre A1 (`Permiso` y `Actor::puede`). Decisiones del dueño: D3 (una tabla por módulo,
misma transacción) y D4 (la ven el Administrador y admin-plataforma). Escenarios 013-R9 a 013-R11.

**Tipo común (`kernel::EventoAuditoria`, archivo nuevo `shared/kernel/src/auditoria.rs`).** Es lo que escribe cualquier
módulo, también `ia` y `publicaciones`. Los campos son privados y se arma con métodos con intención, así no existe un
evento inválido:
- `Autor` (quién originó el cambio): `Equipo(Option<UsuarioId>)`, `Ia { usuario, herramienta }` (la IA siempre pide en
  nombre de una persona y por una herramienta) o `Sistema`. De él salen `actor_tipo`, `usuario_id` y `herramienta`, y la
  combinación «herramienta solo si es IA» no se puede escribir mal.
- `Cambios { antes, despues }`: solo los campos que cambiaron. `Cambios::nuevo` rechaza claves que parecen secretos
  (`token`, `secret…`, `password`, `contraseña`…): es una red de seguridad; la defensa real es que cada adaptador arma
  `cambios` con campos que él escoge.
- `EventoAuditoria::nuevo(empresa, autor, accion, entidad)` (resultado `hecho`) con `.sobre(entidad_id)`,
  `.con_cambios(..)`, `.negado()` y `.en_pedido(id)`. `accion` y `entidad` son `&'static str`: nombres fijos del código.
- Para leer: `RegistroAuditoria` (la vista de una fila) y `CursorAuditoria` (`creado_en` + `id`, que viaja como
  `<micros>_<uuid>`).
- Dos puertos, también en el kernel porque los implementan todos los módulos: `RegistrarAuditoria` (escribir un evento
  suelto, por ejemplo un «negado» de la IA) y `ConsultaAuditoria` (listar las filas de una empresa de un módulo).
`kernel` suma `serde_json` y `time`, que ya están aprobados y en el workspace.

**Tabla `<esquema>.auditoria`** (empresas 0004, usuarios 0006): la forma común EXACTA de la spec. Restricciones:
`actor_tipo` y `resultado` en su lista, `herramienta` solo si `actor_tipo = 'ia'` y obligatoria entonces, la IA siempre
con `usuario_id`, `cambios` objeto con `antes` y `despues` y solo si `resultado = 'hecho'`, `id_pedido` de a lo más 100
caracteres. Seguridad por fila `por_empresa` (`USING` y `WITH CHECK`) con `FORCE`; `crm_app` solo `SELECT` e `INSERT`.
Sin clave foránea a `usuarios` desde `empresas` (ARCH-04): `usuario_id` es un id sin vínculo. Índice
`(empresa_id, creado_en DESC, id DESC)`.

**Misma transacción (013-R9).** El puerto de escritura de cada comando recibe `&Autor`; el caso de uso lo arma con
`Autor::equipo(actor)` sin tocar sus reglas de permiso. El adaptador de salida hace el cambio y el `INSERT` de auditoría
dentro de UNA transacción de `plataforma::bd`: si el cambio falla no se inserta nada y se deshace; si el `INSERT` falla,
se deshace el cambio. Los `cambios` los arma el adaptador a partir de `RETURNING OLD…, NEW…` de PostgreSQL 18 (sin lecturas
de más), solo con lo que cambió. Un comando que no cambia nada (suspender lo ya suspendido) no deja fila. Empresas hoy
escribe sin transacción: pasa a una (`BEGIN`, `set_config` de la empresa, cambio, auditoría, `COMMIT`) porque la tabla de
auditoría tiene seguridad por fila; por eso sus topes en `sentencias.rs` suben más que el de usuarios (que ya la tenía).
Qué se audita (acción · entidad · `entidad_id`):

| Módulo | Comando | accion · entidad · entidad_id | `cambios` |
|---|---|---|---|
| empresas | crear | `crear` · `empresa` · id de la empresa | antes `null`; después: nombre, slug, ruc, zona_horaria, estado |
| empresas | editar | `editar` · `empresa` · id | solo nombre, ruc y zona_horaria que cambiaron |
| empresas | suspender / activar | `suspender` / `activar` · `empresa` · id | `estado` |
| usuarios | agregar | `agregar` · `membresia` · id de la persona | antes `null`; después: rol_id, estado |
| usuarios | cambiar rol | `cambiar_rol` · `membresia` · id de la persona | `rol_id` |
| usuarios | suspender / activar | `suspender` / `activar` · `membresia` · id de la persona | `estado` |
| usuarios | cambiar los permisos de un rol (pieza A) | `cambiar_permisos` · `rol` · id del rol | `antes.permisos_quitados` y `despues.permisos_agregados`; solo la lista que no está vacía |

`entidad_id` de una membresía es el id de la persona: dentro de una empresa es única (`membresias_unica`) y es como la
API la nombra (`…/usuarios/{usuario}`). No se guardan el correo ni el nombre (datos personales). Los roles base no se
auditan: los crea el sistema al crear la empresa y no cambian por acción de una persona.

**Id del pedido.** `plataforma` guarda el `x-request-id` del pedido en una variable de tarea de Tokio
(`tokio::task_local!`, documentada en https://docs.rs/tokio/1.54.2/tokio/macro.task_local.html) con un middleware dentro de
`con_capas`, y el adaptador lo lee al insertar. Así los puertos no cargan con él. El id lo puede mandar el cliente, así que
solo se acepta si tiene a lo más 100 caracteres y todos son ASCII visibles; si no, la fila lleva `id_pedido` nulo.

**La IA (013-R11).** Hoy no hay herramientas de IA en esta rama. Queda listo y probado: `Autor::Ia`, el puerto
`RegistrarAuditoria` (un «negado» sin cambio) y los puertos de escritura, que aceptan cualquier `Autor`. La prueba simula
una herramienta: una fila `hecho` con sus `cambios` y una `negado`, las dos con `actor_tipo = ia`, la herramienta y la
persona en cuyo nombre se pidió.

**Lectura y ruta (013-R10).** Cada módulo implementa `kernel::ConsultaAuditoria` en su adaptador de lectura: una página
de sus filas de la empresa, de la más nueva a la más vieja, dentro de una transacción fijada a la empresa (seguridad por
fila). `apps/api` suma `auditoria.rs`: `Unidas<A, B>` junta dos fuentes por `(creado_en, id)`, y `ServicioAuditoria` exige
`Actor::puede(empresa, Permiso::AuditoriaVer, empresa_activa)` con `Acceso::registrar` (403, o 404 si es ajena) y devuelve la
página. Ruta: `GET /v1/empresas/{e}/auditoria?limite=&despues=` → `{"datos": […], "siguiente": "<cursor>"|null}`. Es una
consulta: no escribe (la prueba de sentencias lo vigila). Ningún módulo lee el esquema de otro: solo se juntan por esta API.

**Dependencia de A (resuelta al juntar las dos ramas).** El Administrador recibe `auditoria:ver` por la migración 0005 de
usuarios y `membresias_de` con permisos, y la ruta lo pide con `Actor::puede`. Cambiar los permisos de un rol (comando de A)
se audita igual que los demás (D3): el adaptador saca los permisos quitados y agregados de los `RETURNING` de la misma
sentencia y anota la fila en la misma transacción; pedir los mismos permisos que ya tenía no anota nada. La prueba con el
Administrador real por Keycloak (Rosa) está en `scripts/e2e.sh`.

**Pruebas.** Dominio y kernel (invariantes, secretos, cursor); casos de uso con dobles (el `Autor` que llega al puerto,
nada se pasa si se niega el permiso); integración contra PostgreSQL (cada comando deja su fila; si el cambio falla no queda
fila; si la fila falla no se guarda el cambio, con un disparador de prueba; `crm_app` sin `UPDATE`, `DELETE` ni `TRUNCATE`; la
seguridad por fila esconde lo ajeno y rechaza escribir en otra empresa; IA simulada; `id_pedido`); ruta (orden, páginas con
cursor entre los dos módulos, 403, 404); E2E (un cambio real deja su fila y la ve admin-plataforma; Gerencia recibe 403);
`sentencias.rs` con los topes nuevos. Las de seguridad, demostradas fallando. Aceptación: `// Aceptación: 013-R9` a `R11`.

## Piezas B y D
Se planean en detalle al empezar cada una, con el mismo formato, sobre lo que quede en `main`.
