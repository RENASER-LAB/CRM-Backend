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

## Pieza B · Invitaciones

Rama `feature/invitaciones`, sobre `main` (A y C ya fusionadas). Escenarios 013-R5 a 013-R8. Decisiones del dueño: D2 (cuenta de
servicio de permiso mínimo), permiso `invitaciones:manejar` (ya en el catálogo; lo tiene el Administrador) y el correo de la
invitación por el módulo `notificaciones` (un `Aviso` nuevo, con su plantilla, por su API pública), hacia Mailpit en local.

**Dónde vive.** En el módulo `usuarios` y su esquema (`usuarios.invitaciones`), porque aceptar crea la persona y su membresía en
la MISMA transacción (ARCH-04: nadie lee tablas ajenas). Es un lado nuevo de comandos y de consultas, con sus propios archivos
(`invitaciones.rs`); las migraciones del módulo las escribe un solo agente: la 0015 (la 0008 es de chats y de la 0010 a la 0014, de la pieza D y la fase 5).

**Tabla `usuarios.invitaciones`** (modelo de `docs/bd/modelo.txt`, con lo que hace falta para los estados): `id`, `empresa_id`,
`email` (minúsculas), `nombre`, `rol_id` (clave compuesta con la empresa, como `membresias`), `acceso` (`contrasena` o `google`),
`token_hash` (SHA-256 en hexadecimal, único: el token nunca se guarda), `estado` (`pendiente`, `aceptada`, `anulada`; «vencida» se
calcula con `expira_en`), `invitado_por` (nulo si invita admin-plataforma sin membresía), `envios` (cuántas veces se mandó), `expira_en`,
`aceptada_en`, `anulada_en`, `creado_en`, `actualizado_en`. Índice único parcial `(empresa_id, email) WHERE estado = 'pendiente'`: una
sola invitación pendiente por correo y empresa. Seguridad por fila `por_empresa` con `FORCE`; sin `DELETE`; `UPDATE` solo de las
columnas que cambian. Una política de SOLO LECTURA `por_token` deja a quien acepta ver la fila de su token (la empresa aún no se
sabe, como `propias` en la 0003): el cliente fija `app.token_hash` en la transacción y después fija la empresa para escribir.

**Token.** 64 caracteres hexadecimales de dos `Uuid::new_v4` (el generador del sistema operativo; `uuid` ya está aprobado), detrás de
un puerto de generación (ARCH-05). El hash lo calcula PostgreSQL (`sha256`, función de serie desde la 11), así no entra ningún
crate de criptografía (`no-inventar.md`). El enlace del correo es `{CRM_URL_APP}/aceptar-invitacion#token=…` (ruta del frontend por
confirmar): el token va en el FRAGMENTO, no en la query, porque el navegador no manda el fragmento al servidor y así no sale en el
`Referer` ni en los registros de un proxy; el frontend lo lee de `location.hash`.

**Rutas** (CQRS: los `GET` son consultas y el resto, comandos):
| Ruta | Permiso | Qué hace |
|---|---|---|
| `POST /v1/empresas/{e}/invitaciones` | `invitaciones:manejar` | invita (`correo`, `nombre`, `rol_id`, `acceso`); 201 sin el token |
| `GET /v1/empresas/{e}/invitaciones` | `invitaciones:manejar` | las pendientes (estado calculado: `pendiente` o `vencida`), de la más nueva a la más vieja, con tope |
| `POST /v1/empresas/{e}/invitaciones/{i}/reenviar` | `invitaciones:manejar` | token nuevo, anula el anterior, renueva el plazo y vuelve a mandar |
| `POST /v1/empresas/{e}/invitaciones/{i}/anular` | `invitaciones:manejar` | la deja anulada, sin borrarla |
| `POST /v1/invitaciones/aceptar` | sesión con correo verificado | `{token}` → crea la membresía con el rol |

**Aceptar (013-R7).** `exigir_sesion` deja además el correo verificado de la sesión (`plataforma::http::CorreoVerificadoActual`, un
extractor nuevo; la introspección ya lo trae). El caso de uso busca la invitación por el hash (política `por_token`), y exige
`pendiente`, no vencida y el MISMO correo; si no, devuelve siempre el mismo 404 `invitacion_no_valida` (no revela cuál de las cuatro
razones fue; la causa va a las trazas). En una sola transacción fijada a la empresa de la invitación: la marca `aceptada` con un
`UPDATE … WHERE estado = 'pendiente' AND expira_en > now()` (si dos pedidos compiten, uno solo gana), crea la persona si es nueva (o
reutiliza la que ya existe) y su membresía con el rol, y anota `aceptar` sobre la invitación y `agregar` sobre la membresía. El enlace
con la cuenta de Keycloak ocurre solo en el pedido siguiente (spec 003: por correo verificado). Si la persona ya es miembro de la
empresa, la invitación no se acepta (409).

**Keycloak (013-R8, D2).** Puerto `CuentasDeAcceso` en `usuarios-application`; adaptador `CuentasKeycloak` en `usuarios-outbound` (el
módulo de identidad no puede ser el dueño: crearía un ciclo entre módulos). Usa `reqwest` 0.12.28 y `oauth2` 5.0 (ya aprobados;
sin crates nuevos): el token de la cuenta de servicio con `client_credentials` (`exchange_client_credentials`), guardado hasta poco
antes de que venza, y tres llamadas de la API de administración, cada una leída en la documentación oficial
(https://www.keycloak.org/docs-api/latest/rest-api/index.html; la versión 26.8.2 no tiene página propia, solo `latest`):
`POST /admin/realms/{realm}/users` (201 con `Location`; 409 si ya existe), `GET /admin/realms/{realm}/users?email=&exact=true` (si
ya existía) y `PUT /admin/realms/{realm}/users/{id}/execute-actions-email?lifespan=` con `["VERIFY_EMAIL","UPDATE_PASSWORD","CONFIGURE_TOTP"]`.
La cuenta nace con `enabled: true` y `emailVerified: false`; Keycloak 26.8.2 NO la marca verificada solo por abrir el enlace (se comprobó en el E2E real), así que `VERIFY_EMAIL` va en la misma lista de acciones: verifica el correo sin mandar un segundo mensaje, y el backend solo acepta a quien lo tiene verificado. Keycloak 26.8.2 también exige que el cliente de la cuenta de servicio lleve el scope `kc-admin-api` (sin él, 401 «Expected audience not available in the token»); el realm de prueba se lo da. En el realm
de prueba, el cliente confidencial `crm-invitaciones` (cuenta de servicio, sin flujos de navegador) tiene SOLO el rol `manage-users` de
`realm-management`. El realm sale de `KEYCLOAK_EMISOR` (`…/realms/crm`); las credenciales, de `CRM_KEYCLOAK_INVITACIONES_CLIENTE` y
`CRM_KEYCLOAK_INVITACIONES_SECRETO` (opcionales: sin ellas, invitar con acceso por contraseña responde 503, y con Google funciona).

**Orden y transacciones (ARCH-06).** Invitar: permiso → datos → una transacción (invitación + auditoría `invitar`) → FUERA de
transacción, la cuenta de Keycloak (si es por contraseña) → el aviso (`EncolarAviso`, su propia transacción, idempotente por
`invitacion:{id}:{envios}`). Si Keycloak o el aviso fallan, la invitación queda pendiente y el error sale (503); «reenviar» repite
los dos pasos (la creación de la cuenta es idempotente). Nunca se espera a Keycloak con una conexión o una transacción abiertas.

**Auditoría.** `invitar`, `reenviar`, `anular` y `aceptar`, entidad `invitacion` con `entidad_id` = la invitación, en la misma
transacción. Sin el correo ni el nombre (datos personales) ni el token: `cambios` lleva `rol_id`, `acceso`, `estado` y `expira_en`.

**Decisiones.** (1) Vigencia de 7 días: confirmada por el dueño (2026-12-16). **Por confirmar con el dueño:** (2) `acceso` obligatorio en el cuerpo (el frontend de hoy no lo manda).
(3) Al anular, la cuenta de Keycloak ya creada NO se borra (sin credenciales no entra; el realm no tiene registro abierto). (4) El
enlace `…/aceptar-invitacion#token=` y `CRM_URL_APP`. (5) El token viaja en el cuerpo del correo en claro y queda en
`notificaciones.envios` hasta que ese módulo limpie sus cuerpos (issue #58). (6) Con el rol de la invitación borrado o cambiado, se usa el rol
guardado. (7) Una persona bloqueada que acepta queda con membresía pero sin acceso.

**Revisión de la pieza (B9).**
- **Rol de Administrador (013-R13, issue #45).** UNA función de regla, `Facultad::puede_cambiar_rol(antes, despues)` en
  `usuarios-domain/src/administrador.rs`, para invitar, agregar y cambiar de rol (en los dos sentidos). El caso de uso saca la
  `Facultad` del actor (`Facultad::de`: admin-plataforma o membresía ACTIVA de la empresa con el rol Administrador) y se la pasa al
  puerto de escritura; el adaptador aplica la regla DENTRO de la transacción que escribe y con la fila que esa misma sentencia
  devolvió (`RETURNING` con el rol de antes, `old.rol_id`, y el de ahora), así que no hay carrera: si no se cumple sale sin confirmar
  y se deshace todo. El rol de Administrador se reconoce por el dato de la base (`es_sistema` y el nombre del rol base; los dos los
  escribe el sistema, nadie crea ni renombra roles y el nombre es único por empresa), nunca por un texto de la petición. Sin
  sentencias de más: el rol viene en las mismas sentencias que ya escribían. Respuesta: 403 `solo_administrador`. **Ampliación
  (decisión del dueño, 2026-12-17):** suspender y reactivar a un Administrador pasa por la MISMA función (cinco acciones en total):
  el rol que se mira es el vigente de la fila que el `UPDATE` de estado acaba de escribir, y la regla es
  `puede_cambiar_rol(Some(es_administrador), es_administrador)`. Quien solo maneja personas suspende y reactiva a los demás roles
  como siempre.
- **Topes contra el abuso del correo (013-R14).** Máximo 5 envíos por invitación (el primero cuenta), 1 minuto entre envíos y 50
  invitaciones por empresa en 24 horas (constantes en `usuarios-domain`). La hora sale del `Reloj` del caso de uso y viaja al
  almacén (`ahora`). Nueva columna `ultimo_envio_en` en la 0015 (sin tabla nueva). Reenviar es un solo `UPDATE` con los dos topes en
  su `WHERE` (el segundo de dos reenvíos simultáneos espera la fila y vuelve a mirar). Crear toma un candado de aviso de PostgreSQL
  por empresa (`pg_advisory_xact_lock`, hasta el fin de la transacción) y cuenta e inserta en UNA sentencia que arranca después del
  candado: contar sin candado deja pasar a las simultáneas. Al pasarse, el almacén devuelve el tope ANTES de que el caso de uso
  llame a Keycloak o al correo. HTTP: 429 `demasiados_envios`, `envio_muy_reciente` o `demasiadas_invitaciones` (`ErrorHttp::
  demasiadas_solicitudes`).
- **Decisión consciente: cuenta de Keycloak que ya existe.** Si la cuenta ya existe y está SIN verificar, se le piden por correo la
  verificación, la contraseña y el segundo factor (`VERIFY_EMAIL`, `UPDATE_PASSWORD`, `CONFIGURE_TOTP`); si ya está VERIFICADA (la
  persona ya entró alguna vez), no se le pide nada, para que quien invita no pueda obligar a una cuenta ajena a rehacer su
  contraseña ni su segundo factor.
- **El token no es un identificador.** Sigue con dos `Uuid::new_v4` (es un secreto de 244 bits al azar, no un id de fila): los
  identificadores de filas van en UUID v7 y los crea la base con `uuidv7()`, pero un v7 lleva la hora y es predecible en parte.
- **Menores.** La vista de una invitación trae el `es_sistema` real del rol; el enlace lleva el token en el fragmento (`#token=`).

**Segunda revisión de la pieza (B10).**
- **Reenviar es la sexta acción de la regla del Administrador (013-R13).** El puerto recibe un `Reenvio` (token, plazo, `ahora` y
  `Facultad`); el adaptador aplica `puede_cambiar_rol(None, es_administrador)` con el rol que devolvió el mismo `UPDATE` y, si no se
  cumple, sale sin confirmar (el token no cambia, no se anota ni se manda nada).
- **Aceptar exige el hash del token en el mismo `UPDATE`** (`token_hash = sha256($4)`): si un reenvío cambió el token entre buscar la
  invitación y aceptarla, el anterior ya no sirve.
- **Una sola manera de reconocer al Administrador:** `usuarios_domain::es_rol_administrador(nombre, es_sistema)`. Se quitó
  `es_rol_protegido`; las sentencias que lo piden en SQL usan los mismos dos datos (`es_sistema AND nombre = 'Administrador'`).
- **Sobre sí mismo y último Administrador (013-R15).** Los casos de uso niegan cambiarse el rol o suspenderse a uno mismo
  (`actua_sobre_si_mismo`, 403 `no_sobre_si_mismo`). El adaptador toma un candado de aviso por empresa (`pg_advisory_xact_lock`,
  `usuarios/outbound/src/administradores.rs`) ANTES del `UPDATE` de rol o de suspensión; si la persona era un Administrador activo y
  deja de serlo, cuenta en esa transacción los Administradores activos que quedan y, si no queda ninguno, sale sin confirmar
  (409 `ultimo_administrador`). Reactivar no toma el candado. Cuesta una sentencia más en cambiar rol y suspender (`sentencias.rs`).
- **Invitaciones de Administrador de quien deja de serlo (013-R16).** En esa misma transacción se anulan, con su fila `anular`, sus
  invitaciones pendientes con rol de Administrador; las demás siguen.
- **Decisiones conscientes (límites conocidos, para que el dueño las vea):**
  - Un envío fallido (Keycloak o el correo caídos) cuenta para el tope de 5 envíos y para la espera de un minuto: el contador sube
    en la transacción que guarda, antes de llamar afuera, porque así no hay forma de saltarse el tope reintentando.
  - Anular una invitación (a mano o por 013-R16) quita el acceso al CRM, pero la cuenta de Keycloak ya creada sigue existiendo (ver
    la decisión 3 de arriba): sin membresía no entra a ninguna empresa.
  - La `Facultad` del actor se lee al inicio del pedido, con sus membresías (`Facultad::de`). Si a quien actúa lo degradan o lo
    suspenden mientras su pedido corre, ese pedido todavía decide con la facultad de antes. El rol de la persona sobre la que se
    actúa sí es el vigente de la transacción.

**Pruebas.** Dominio (estados, vigencia, correo, token), casos de uso con dobles (orden, errores, nada pasa sin permiso), integración
contra PostgreSQL (seguridad por fila, `por_token`, carrera de dos aceptaciones, auditoría atómica, sin `DELETE`), adaptador de Keycloak
contra un servidor de mentira (token, creación, 409, ejecución de acciones, sin filtrar el secreto), rutas (403, 404, enlaces vencidos,
usados, de otro correo), aviso (plantilla) y E2E con Keycloak y Mailpit reales. Las de seguridad, demostradas fallando.

## Pieza D
Se planea en detalle al empezar, con el mismo formato, sobre lo que quede en `main`.
