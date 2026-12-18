# Spec 017 · Plan técnico

> **Retirado el 2026-12-17 (el chatbot va aparte, decisión del dueño del 2026-12-16):** todo lo que este documento dice de el bot (`ComandosBot`, `/v1/bot/…`, `ROL_BOT`, `exigir_bot`, la cuenta por número, la calificación, `pedir_pase`, `devolver_al_bot`) y la prueba `chats_bot.rs`. Ya no existe; ver «Retirado el 2026-12-17» en `spec.md`. Se conserva como historia. Los nombres que quedan: `RecibirMensajes`, `SalidaDeMensajes` y `ServicioMensajeria` (casos de uso internos, sin ruta HTTP) y la migración `0006_sin_chatbot.sql`.

Una sola pieza (rama `feature/fase-3-chats`), sobre `feature/fase-2-auditoria` y, cuando esté en `origin`,
`feature/fase-3-contactos` (spec 015). Las reglas de `arquitectura.md` (hexagonal, ARCH-01..08, §7 SOLID, §8 CQRS ligero) y
las de `AGENTS.md` mandan. Documentación leída para decidir (versiones de `Cargo.lock`): Axum 0.8.9
(https://docs.rs/axum/0.8.9), SQLx 0.9.1 (https://docs.rs/sqlx/0.9.1), PostgreSQL 18 (`FOR UPDATE SKIP LOCKED`, `RETURNING
old/new`, https://www.postgresql.org/docs/18/), introspección de tokens RFC 7662 y Keycloak 26 (cuentas de servicio y flujo
`client_credentials`, https://www.keycloak.org/docs/latest/server_admin/#_service_accounts). Sin crates nuevos.

## Capas y crates (`modules/conversaciones/`)
| Crate | Responsabilidad |
|---|---|
| `conversaciones-api` | Lo que otros módulos pueden usar: [`SalidaDeMensajes`] (arrendar la cola de salida y confirmar la entrega). Hoy lo usa el bot por la API HTTP; la pieza de Meta lo usará directo. Solo depende de `kernel` |
| `conversaciones-domain` | `Conversacion` (estados y transiciones con sus reglas), valores validados (`TextoMensaje`, `Nota`, `MotivoCierre`, `EstadoEntrega`, `Busqueda`…), la ventana de 24 h y los errores de dominio. Sin hora propia: recibe `ahora` |
| `conversaciones-application` | Puertos, casos de uso del equipo (`ComandosChats`, `ConsultasChats`) y del bot (`ComandosBot`), vistas y el error del módulo |
| `conversaciones-inbound` | Rutas HTTP del equipo (`/v1/empresas/{e}/…`) y del bot (`/v1/bot/empresas/{e}/…`) con sus DTO |
| `conversaciones-outbound` | PostgreSQL (escritura, lectura, cola de salida, auditoría), `contactos-api`, `empresas-api` y `usuarios-api` |

## Esquema `conversaciones` (migración `0001`)
Una migración, que corre DESPUÉS de empresas, usuarios y contactos (las claves foráneas apuntan a sus tablas).
- Todas las tablas: `empresa_id uuid NOT NULL REFERENCES empresas.empresas`, política `por_empresa` (`USING` y `WITH CHECK`) y
  `FORCE ROW LEVEL SECURITY`. Las claves foráneas internas son compuestas `(empresa_id, id)`: una fila no puede apuntar a otra
  empresa ni siquiera por error del código (017-A33).
- `conversaciones`: restricciones de coherencia (`estado = 'equipo'` ⇔ `asesor_id` no nulo; `cerrada` ⇔ `motivo_cierre` y
  `cerrada_en`), `version` para que dos cambios a la vez no se pisen, un solo chat abierto por (contacto, canal) con un índice
  único parcial (`WHERE estado <> 'cerrada'`) y los índices de la bandeja: `(empresa_id, canal_id, estado, ultimo_mensaje_en DESC)`.
- `mensajes`: único `(empresa_id, id_externo)`; `estado_entrega` solo para el equipo; índice `(conversacion_id, enviado_en, id)`.
- `salidas`: una fila por mensaje del equipo (`mensaje_id` es su clave), escrita en la misma sentencia que el mensaje.
- `asesor_id`, `responsable_id`, `autor_id`, `de_id` y `a_id` apuntan a `usuarios.membresias (empresa_id, usuario_id)` (clave
  `membresias_unica`): la base garantiza que son de la empresa. `contacto_id` apunta a la clave de `contactos.contactos`.
- `GRANT` mínimo (`crm_app`): `SELECT` en todo; `INSERT` solo en `conversaciones`, `mensajes`, `salidas`, `conversacion_pases`,
  `calificaciones`, `notas` y `auditoria`, y también en números, usos, plantillas y respuestas rápidas, que administra el Administrador (D8);
  `UPDATE` por columnas: en `conversaciones` lo que cambian sus transiciones, en `salidas` su estado y arriendo y, en `mensajes`,
  solo `estado_entrega` e `id_externo`; `DELETE` solo en `linea_usos` (quitar un uso de un número, con auditoría) y nunca `TRUNCATE`.
- La auditoría, con la forma exacta de la spec 013 (como `usuarios.auditoria`).

## Reglas del dominio (`Conversacion`)
Cada transición es un método con intención que valida, cambia la entidad y devuelve lo que hay que guardar; la entidad guarda
con `version`. `ahora` y las personas llegan por parámetro (ARCH-05).
| Método | Reglas |
|---|---|
| `tomar(persona, responsable)` | no `cerrada`, sin asesor, y el número sin responsable o él mismo |
| `responder(persona, contenido, ahora)` | solo quien lo tiene (`equipo` y su asesor); texto libre solo con la ventana abierta (`ultimo_mensaje_contacto_en + 24 h > ahora`); plantilla siempre |
| `pasar(persona, a, nota)` | solo quien lo tiene; `a` distinto; nota obligatoria. Que `a` sea del equipo lo comprueba el caso de uso |
| `devolver_al_bot(persona)` | solo quien lo tiene; → `bot`, sin asesor |
| `resolver(persona, motivo)` | solo quien lo tiene; → `cerrada` |
| `pedir_pase(motivo, resumen)` | solo desde `bot` → `esperando` |
`ErrorChat` dice por qué (`NoEsSuyo`, `YaTomado`, `NoEsElResponsable`, `Cerrada`, `VentanaCerrada`, `EstadoInvalido`, `ASiMismo`…).
La ventana y los motivos son datos del dominio, no de SQL.

## Casos de uso
- **Equipo.** `ComandosChats::{tomar, responder, pasar, devolver_al_bot, resolver, anotar}` y `ConsultasChats::{lineas, listar,
  ver, respuestas_rapidas, plantillas}`. Todo empieza con `Actor::puede(empresa, ChatsAtender | ChatsVer, activa)` y
  `Acceso::registrar` (403/404, igual que usuarios). Los comandos cargan el chat, aplican la transición del dominio y guardan
  con la versión; un 0 filas es `conflicto_version` (409). La persona del actor sale de su membresía activa en la empresa; un
  admin-plataforma sin membresía no puede tomar ni pasar (403): no habría asesor al que apuntar.
- **Bot.** `ComandosBot::{recibir_mensaje, registrar_mensaje_del_bot, pedir_pase, calificar}` y
  `SalidaDeMensajes::{arrendar, confirmar}`. No reciben actor: la autenticación (rol `bot`) ya la hizo la capa HTTP; la
  auditoría lleva `Autor::sistema()`. `recibir_mensaje`: (1) si el `id_externo` ya existe devuelve lo que había (sin llamar a
  contactos); (2) `BuscarOCrearContacto::buscar_o_crear_por_telefono`; (3) UNA transacción: busca el chat abierto del
  contacto en ese número o lo crea (carrera resuelta por el índice único parcial), inserta el mensaje con `ON CONFLICT DO
  NOTHING`, sube `ultimo_mensaje_*` y copia nombre y teléfono, y anota la auditoría.
- **Puertos de salida.** Escritura: `CargarConversacion`, `GuardarTransicion`, `GuardarRespuesta` (mensaje + cola en la misma
  transacción), `GuardarNota`, `RegistrarEntrante`, `RegistrarMensajeDelBot`, `GuardarCalificacion`, `ColaDeSalida`. Lectura:
  `LeerLineas`, `LeerConversaciones`, `LeerDetalle`, `LeerRespuestasRapidas`, `LeerPlantillas`. Otros módulos: `ConsultaEmpresa`
  (por `empresas-api`), `ConsultaAsesores` (por `usuarios-api::ConsultaPersonas`: ¿es del equipo con `chats:atender`?),
  `ContactosDelChat` (por `contactos-api`) y `Reloj`.

## La cola de salida (D4)
`POST …/mensajes` guarda el mensaje (`autor_tipo = equipo`, `desde = crm`) y su fila `pendiente` en `salidas` en una sola
transacción: nunca queda un mensaje del equipo sin su salida ni al revés. El bot llama `POST /v1/bot/empresas/{e}/cola-salida/arrendar`
con un tope de mensajes: una sola sentencia `UPDATE … FROM (SELECT … FOR UPDATE SKIP LOCKED)` toma los más antiguos
`pendiente` o `arrendada` con el arriendo vencido, sube `intentos` y corre `arrendada_hasta` 120 s; los que ya llegaron a 5
intentos pasan a `fallido` en la misma sentencia en vez de arrendarse. `POST …/cola-salida/{mensaje}/confirmacion` cambia
`estado_entrega` solo hacia delante (`enviado` → `entregado` → `leido`; `fallido` solo antes de `entregado`) y cierra la
salida; una confirmación atrasada responde 200 con el estado actual. Mañana Meta lo consume por `SalidaDeMensajes`.

## El bot y la identidad
- `identidad-domain`: `Sesion` suma `es_bot()` (rol de realm `bot`, constante `ROL_BOT`).
- `identidad-application`: `ResolverBot` (valida el token y exige el rol) y un error nuevo `NoEsBot` (403). `ResolverActor`
  rechaza el token de una cuenta de servicio con `CuentaDeServicio` (403): una cuenta de servicio nunca actúa como persona.
- `identidad-inbound`: `exigir_bot`, hermano de `exigir_sesion`, para el router `/v1/bot`.
- Realm de prueba (`deploy/local/keycloak/crm-realm.json`): rol de realm `bot`, cliente confidencial `bot-whatsapp` con cuenta de
  servicio, solo `client_credentials`, mapper de audiencia `crm-backend` (como `crm-pruebas`), y el usuario de la cuenta de
  servicio con el rol `bot`. Secreto solo de desarrollo.

## Auditoría
`conversaciones.auditoria` con `plataforma::sql_insertar_auditoria!`. Acciones (`entidad`): `tomar`, `responder`, `pasar`,
`devolver_al_bot`, `resolver` (`conversacion`), `anotar` (`nota`), `recibir_mensaje` y `registrar_mensaje_del_bot` (`mensaje`),
`pedir_pase` (`conversacion`), `calificar` (`calificacion`), `arrendar` (`salida`, solo si arrendó algo) y
`confirmar_entrega` (`mensaje`). `cambios` lleva ids, estados y cantidades; nunca el texto de un mensaje ni de una nota ni el
teléfono. `apps/api` suma la fuente a `Unidas` para `GET …/auditoria`.

## Rutas
Equipo (`chats:ver` lee, `chats:atender` cambia): `GET …/lineas`, `GET …/conversaciones`, `GET …/conversaciones/{c}`, `POST
…/conversaciones/{c}/{tomar,mensajes,pasar,devolver-al-bot,resolver,notas}`, `GET …/respuestas-rapidas`, `GET …/plantillas`.
Bot: `POST /v1/bot/empresas/{e}/mensajes-entrantes`, `…/conversaciones/{c}/mensajes-del-bot`, `…/conversaciones/{c}/pase`,
`…/conversaciones/{c}/calificacion`, `…/cola-salida/arrendar`, `…/cola-salida/{mensaje}/confirmacion`.
Errores: `YaTomado`→409 `chat_ocupado`; versión que cambió→409 `conflicto_version`; `NoEsSuyo`→403 `no_es_suyo`; `NoEsElResponsable`→403
`no_es_el_responsable`; `VentanaCerrada`→422 `ventana_cerrada`; `PlantillaNoDisponible`→422 `plantilla_no_disponible`;
`EstadoInvalido`→409 `estado_invalido`; chat resuelto→409 `chat_resuelto`. Lo ajeno es siempre 404.

## CQRS
Los GET usan `consultas.rs` + puertos `Leer…` con SQL directo y vistas (`…Vista`); los POST pasan por el dominio. La prueba de
arquitectura suma `conversaciones` a `MODULOS_CQRS` con sus entidades y datos de escritura.

## Pruebas (cinco tipos)
Unitarias: dominio (cada regla con su camino que falla). Casos de uso con dobles de los puertos
(`conversaciones-application/tests`). Integración contra PostgreSQL 18 con Keycloak de mentira (`apps/api/tests/chats.rs`) y
la prueba directa de migración 0008. Aceptación: `// Aceptación: 017-A#`. E2E: sección «Chats» de `scripts/e2e.sh` con el bot
de prueba por `client_credentials`. El bot y la cola (`apps/api/tests/chats_bot.rs`). Seguridad (`apps/api/tests/chats_seguridad.rs`): RLS, `GRANT`, 401/403/404, cuenta de
servicio cruzada, ventana de 24 h, tomar o resolver sin ser el dueño y entradas hostiles; cada una **demostrada fallando**
(se rompe la regla, se ve fallar, se restaura). Viajes: `apps/api/tests/sentencias.rs`.

## Lectores simultáneos de la cola (#105, A48)

Los lectores deben saltar también las filas agotadas que ya tomó otro lector. El cierre de la salida y el cambio
del mensaje a fallido siguen en una sentencia y la misma transacción. La siguiente lectura recoge lo que quede libre.
Se aplica el patrón de PostgreSQL 18 para [reservar filas de una cola](https://www.postgresql.org/docs/18/sql-select.html#SQL-FOR-UPDATE-SHARE)
antes de [actualizar el conjunto elegido](https://www.postgresql.org/docs/18/sql-update.html#SQL-UPDATE-EXAMPLES).
