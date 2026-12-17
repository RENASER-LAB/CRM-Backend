# Spec 017 · Fase 3, pieza 2: chats (bandeja de conversaciones, sin bot)

**Estado:** decidida por el dueño el 2026-12-15 (plan «Fase 3» aprobado en un artifact,
https://claude.ai/artifact/PyGdBHwyLzHZYD51z5ttKj). **Rama:** `feature/fase-3-chats`, sobre `feature/fase-2-auditoria` y,
al existir, `feature/fase-3-contactos` (spec 015).

## Retirado el 2026-12-17: el chatbot va aparte
El dueño decidió (2026-12-16, regla en `AGENTS.md`) que el chatbot lo lleva él fuera de este repositorio y que conectarlo es a
futuro; aquí no se construye nada para él. Por eso se retiró de esta spec (lo tachado o marcado «Retirado» abajo se conserva como historia):
- **Rutas:** todo `/v1/bot/empresas/{e}/…` (mensajes entrantes, mensajes del bot, pase, calificación, `cola-salida/arrendar` y
  `confirmacion`) y `POST …/conversaciones/{c}/devolver-al-bot`. La identidad del bot (rol de realm `bot`, `exigir_bot`,
  `ResolverBot`, los clientes `bot-whatsapp-a` y `-b` del realm de prueba).
- **Datos:** el estado `bot` (un chat nuevo nace `esperando`, también el de tema `contratacion`), la sección `bot` de la bandeja,
  el motivo de cierre `bot` (los que había pasan a `no_responde`), el destino `bot` de un pase (pasan a `cola`), el autor `ia` de un
  mensaje (pasan a `sistema`), la tabla `calificaciones`, la columna `lineas_whatsapp.client_id` con su política y su función
  (`del_cliente_bot`, `linea_del_cliente`, `app.cliente_bot`) y `lineas_whatsapp.marca_id` (la marca de un número es la de su
  canal). Migración `0006_sin_chatbot.sql`.
- **Se queda:** la bandeja del equipo (tomar, responder, pasar, resolver, notas, leído, reenviar, asesores), los números, las
  plantillas, las respuestas rápidas, los canales y la **cola de salida** (`salidas`: la llenan responder, reenviar y
  `EncolarPlantilla`; quien la vacíe es `SalidaDeMensajes`: arrendar con tope y vencimiento, y confirmar la entrega, como caso de uso interno sin ruta HTTP, con la empresa y el número que trae quien llama; el envío real se escribirá al conectar WhatsApp). La **recepción** de un mensaje de un contacto sigue como
  caso de uso interno `RecibirMensajes` (sin ruta HTTP): lo usará la conexión con WhatsApp; el E2E y la demo la corren con el
  ejemplo `apps/api/examples/recibir_mensaje.rs`.
- **Decisiones retiradas:** D5 (API y cuenta del bot), D7 (el chat nuevo entra con el bot: ahora entra
  `esperando`), D9 y D11 (cuenta por número y su alta), y de D13 solo queda que el `id_externo` es único por número.
- **Requisitos retirados:** 017-R13, R15 y R21; R12 y R14 siguen como casos de uso internos sin ruta HTTP; R9 sin `devolver-al-bot` ni el motivo `bot`.
- **Escenarios retirados:** A7, A21, A22, A38, A42 y A47; cambian A2, A12, A17, A19, A20, A23, A24, A25, A26, A34, A37 y A43; nuevo, A51.

## Qué y por qué
Atención al cliente atiende hoy chats de prueba (`../crm-prototipo/src/modulos/conversaciones/`). Este módulo es la
**bandeja real**: los números de WhatsApp de la empresa, los chats de cada contacto, quién los tiene, qué se dijo y qué
sigue. El equipo toma un chat, responde, lo pasa a otra persona o lo resuelve; Gerencia lo lee. (Hasta el 2026-12-16 también lo devolvía al bot: retirado.)

**El chatbot es externo** (Python, del dueño): aquí NO se construye bot ni IA, ni hay webhook de Meta (WhatsApp real va al
final, en otra pieza). El bot habla con este servicio por una API propia, autenticada con una cuenta de servicio de
Keycloak, y es quien envía los mensajes del equipo: los lee de una **cola de salida** y confirma la entrega. El envío está
detrás de un puerto de salida, para que más adelante Meta envíe directo sin tocar los casos de uso.

## Decisiones del dueño (2026-12-15)
- **D1:** módulo `conversaciones` de cinco crates (`api`, `domain`, `application`, `inbound`, `outbound`), esquema propio
  `conversaciones` con su registro de migraciones de SQLx (ARCH-04), seguridad por fila con `FORCE` por `empresa_id`,
  `crm_app` con mínimo privilegio y CQRS ligero (arquitectura §8, con su prueba de arquitectura al día).
- **D2:** cada cambio deja su fila en `conversaciones.auditoria`, en la MISMA transacción, con `kernel::EventoAuditoria` y
  `plataforma::auditoria` (spec 013, D3). Lo que hace el bot lleva `actor_tipo = sistema`.
- **D3:** permisos nuevos al final de `kernel::Permiso`, después de los de contactos: `chats:ver` y `chats:atender`.
  Administrador: los dos. Atención al cliente y Coordinación de marketing: los dos. Gerencia y Marketing: solo ver.
  Su migración (catálogo y permisos de los roles, también del Administrador de las empresas que ya existen) es
  `usuarios` **0008** (la 0007 es de contactos).
- **D4 (cambia el 2026-12-17):** los mensajes del equipo salen por una **cola de salida**; la lee quien envíe (hoy nadie) con `SalidaDeMensajes`, la envía y confirma. Sin ruta HTTP.
- **D5 (retirada el 2026-12-17, ver arriba):** la API del bot vive en `/v1/bot/empresas/{e}/…` y se autentica con una cuenta de servicio de Keycloak (cliente
  confidencial `bot-whatsapp`, rol de realm `bot`), validada por introspección como las sesiones de las personas.
- **D6:** el contacto lo pone el módulo `contactos` (spec 015) por su API pública `contactos-api`; aquí no se duplica nada
  suyo.

## Decisiones del dueño (2026-12-16)
- **D7 (retirada el 2026-12-17, ver arriba):** un mensaje a un chat resuelto abre un chat nuevo, que entra con el bot (como ya estaba).
- **D8:** el Administrador da de alta y edita los números (línea, marca y responsable), las respuestas rápidas y las plantillas,
  con un permiso nuevo `chats:administrar` (solo el Administrador; migración usuarios 0008, también para las empresas que ya
  existen). Al conectar Meta, las plantillas se sincronizan desde allá.
- **D9 (retirada el 2026-12-17, ver arriba):** la cuenta de servicio del bot es **por número**. Cada número de WhatsApp es de una marca de la empresa y tiene su
  propio cliente de Keycloak (`client_id`, guardado en `lineas_whatsapp`). Esa cuenta solo lee y escribe los chats y la cola de
  salida de su número: la empresa y la línea salen de la cuenta, no de la ruta; si la ruta trae otra empresa u otra línea, 404.
- **D10 (por defecto, decididas por el dueño):** pasar un chat a quien no es el responsable del número se permite, como en el
  frontend; `POST …/conversaciones/{c}/leido` marca el chat como leído; `GET …/asesores` trae solo a quienes tienen `chats:atender`
  y están activos; un mensaje `fallido` se reenvía con `POST …/mensajes/{m}/reenviar`; las notas siguen en `conversaciones.notas`
  por ahora; los adjuntos quedan para el módulo de archivos, en otra pieza; la marca del chat sale de la línea.

## Decisiones del dueño (2026-12-16, tras la primera revisión)
- **D11 (decidida; retirada el 2026-12-17, ver arriba):** la cuenta del bot (`client_id`) de un número la enlaza **solo admin-plataforma**, que es quien la crea en
  Keycloak. El Administrador de la empresa da de alta y edita el número, pero no puede fijar, cambiar ni quitar su `client_id`: si lo
  manda (al crear o al editar), **403 `sin_permiso`** (se eligió 403 y no 422 porque el pedido es válido; lo que falta es permiso).
  Así una empresa no puede apropiarse de la cuenta de otra, y el 409 `ya_existe` por un `client_id` repetido solo lo recibe
  admin-plataforma: a una empresa nunca le cuenta que una cuenta ya está tomada. No hay ruta nueva: es el mismo campo `client_id` de
  `POST …/lineas` y `PATCH …/lineas/{l}`, solo para admin-plataforma.
- **D16 (decidida, issue #28):** el teléfono de un número sigue siendo único en todo el sistema (Meta lo asocia a una sola cuenta),
  pero **no se le dice a una empresa que está en otra**. Si el teléfono del alta ya es de OTRA empresa, el Administrador recibe 409
  `alta_no_disponible` («No se pudo dar de alta este número o cuenta. Escríbele a soporte.»); si es de SU empresa, sigue el 409
  `ya_existe`; admin-plataforma recibe 409 `ya_existe_en_otra_empresa`, el motivo real. Para distinguirlos no se agrega ninguna lectura
  que salte la seguridad por fila: tras el choque se pregunta, con la transacción fijada a la empresa, si el valor es suyo (lo
  ajeno no aparece). La causa real queda en las trazas (`alta rechazada: el valor ya es de otra empresa`) con el id de la empresa y el
  campo, sin el teléfono. El mismo código lo usan los canales de redes (spec 026, D7). El `client_id` y la cuenta del bot no entran aquí: el chatbot se
  maneja aparte.
- **D12 (decidida):** una plantilla nace `pendiente`. Si al editarla cambia el nombre, el idioma, la categoría o el cuerpo, vuelve a
  `pendiente` (el texto nuevo necesita aprobación). Marcarla `aprobada` o `rechazada` (mandar `estado_meta`, al crear o al editar) lo
  hace solo admin-plataforma, y más adelante Meta; el Administrador recibe 403. Un `estado_meta` explícito de admin-plataforma gana
  sobre el reinicio. Reenviar un mensaje con plantilla vuelve a comprobar que la plantilla siga aprobada y sea del número del chat.
- **D13 (decisión técnica del coordinador):** el `id_externo` es único **por número** (`empresa_id`, `canal_id`, `id_externo`); la
  cuenta de un número no puede ocupar ni sondear los ids de otro (migración `0002_id_externo_por_numero.sql`, con `canal_id` en
  `mensajes`).

## Forma de los datos (esquema `conversaciones`)
Todas las tablas llevan `empresa_id` y seguridad por fila. Los nombres siguen `docs/bd/modelo.txt`; donde el modelo dice
`membresias` (`asesor_id`, `responsable_id`, `autor_id`, `de_id`, `a_id`) la columna guarda el **id de la persona**
(`usuario_id`), que es como la API nombra a una membresía dentro de una empresa (`…/usuarios/{usuario}`).

| Tabla | Qué es | Lo que trae |
|---|---|---|
| `canales` | cada número conectado | `plataforma` (`whatsapp`, `facebook`, `instagram`, `tiktok`), `nombre`, `id_externo`, `estado` (`conectado`, `desconectado`). Solo las columnas que chats usa |
| `lineas_whatsapp` | lo propio de un canal de WhatsApp | `telefono_e164` (único), `responsable_id` (una sola persona o ninguna) |
| `linea_usos` | para qué sirve cada número | `uso` (texto) |
| `conversaciones` | cada chat con un contacto en un canal | `contacto_id`, `canal_id`, `tema` (`cliente`, `contratacion`), `estado` (`esperando`, `equipo`, `cerrada`), `asesor_id`, `motivo_cierre` (`inscrito`, `no_interesa`, `no_responde`), `leida_hasta`, `ultimo_mensaje_contacto_en`, `ultimo_mensaje_en`, `contacto_nombre` y `contacto_telefono` (copia para buscar y listar), `version`, `iniciada_en`, `cerrada_en` |
| `mensajes` | cada mensaje | `autor_tipo` (`contacto`, `equipo`, `sistema`), `autor_id`, `desde` (`app`, `crm`), `plantilla_id`, `tipo` (`texto`, `imagen`, `audio`, `video`, `documento`, `plantilla`), `contenido`, `id_externo` (único por número), `canal_id` (el del chat), `estado_entrega` (`enviado`, `entregado`, `leido`, `fallido`), `enviado_en` |
| `salidas` | la cola de salida: un mensaje del equipo por fila | `estado` (`pendiente`, `arrendada`, `terminada`), `intentos`, `arrendada_hasta` |
| `conversacion_pases` | cada vez que el chat cambia de manos | `de_id`, `a_id`, `destino` (`persona`, `cola`; `cola` solo se lee: lo que ya estaba guardado), `motivo`, `resumen` |
| `notas` | apuntes del equipo sobre una persona | `contacto_id`, `conversacion_id`, `autor_id`, `texto` |
| `plantillas` | plantillas de WhatsApp aprobadas por Meta | `canal_id`, `nombre`, `idioma`, `categoria`, `cuerpo`, `estado_meta` |
| `respuestas_rapidas` | textos listos para el asesor | `titulo`, `texto` |
| `auditoria` | la forma común de la spec 013 | |

**Ciclo de un chat.** Nace `esperando` (todo chat nuevo, sea cual sea su tema); alguien lo toma (`esperando` → `equipo`, con su
asesor); quien lo tiene lo pasa a otra persona (sigue en `equipo`) o lo resuelve (→ `cerrada`, con motivo). Un mensaje del contacto a un chat cerrado abre un chat nuevo.

**Secciones de la bandeja:** `espera` = `esperando`; `atendiendo` = `equipo`; `resuelto` = `cerrada` (la sección `bot` se retiró).
**Orden:** esperando, equipo, cerrada; dentro de cada uno, el de mensaje más reciente primero.

**Ventana de 24 h.** El equipo escribe texto libre hasta 24 h después del último mensaje del contacto; pasado ese tiempo, o
si el contacto nunca escribió, solo puede mandar una plantilla aprobada del número del chat.

## Requisitos
- **017-R1** El módulo `conversaciones` tiene sus cinco crates, su esquema, su migración y su registro propio
  (`conversaciones._sqlx_migrations`). Todas las tablas llevan seguridad por fila con `FORCE` por `empresa_id`; `crm_app` no es
  dueño y no puede borrar (salvo los usos de un número, `linea_usos`, que el Administrador edita por D8 y quedan en la auditoría) ni tocar `auditoria`, `mensajes` (salvo `estado_entrega` e `id_externo`), `conversacion_pases`,
  ni `notas`: solo agrega y lee.
- **017-R2** `chats:ver` y `chats:atender` entran al catálogo (`kernel::Permiso` y `usuarios.permisos`, que una prueba compara)
  y los roles base nacen con los permisos de D3. La migración 0008 de `usuarios` los da a los roles de las empresas que ya
  existen, el Administrador incluido.
- **017-R3** `GET …/lineas` lista los números de la empresa con su responsable, sus usos y cuántos chats esperan en cada uno.
- **017-R4** `GET …/conversaciones` lista por cursor (`despues`, `limite`) y filtra por línea (`linea`), sección (`seccion`) y
  búsqueda (`q`). La búsqueda con solo dígitos mira solo el teléfono; con otra cosa, el nombre sin distinguir mayúsculas ni
  tildes. Los caracteres especiales de `q` valen como texto, nunca como SQL ni como comodines. El orden es el del ciclo.
- **017-R5** `GET …/conversaciones/{c}` trae el chat con sus mensajes por página (los más nuevos primero en el cursor, cada
  página en orden de lectura), su último pase a la cola (si ya estaba guardado), la nota del último pase entre asesores, las notas de la
  persona y cuántos mensajes no ha leído el equipo.
- **017-R6** `POST …/tomar`: solo el responsable del número o, si el número no tiene responsable, cualquiera con
  `chats:atender`. El chat pasa a `equipo` con su asesor. Dos personas a la vez: una gana y la otra recibe 409.
- **017-R7** `POST …/mensajes` responde: solo quien tiene el chat (`equipo` y su asesor). Con la ventana cerrada solo admite
  una plantilla aprobada del número del chat. El mensaje y su fila en la cola de salida se guardan en una sola transacción.
- **017-R8** `POST …/pasar` pasa el chat a otra persona del equipo (con `chats:atender` y membresía activa) con una nota
  obligatoria; solo quien lo tiene y nunca a sí mismo.
- **017-R9** `POST …/resolver`: solo quien tiene el chat. Pide un motivo (`inscrito`, `no_interesa` o `no_responde`) y deja el chat
  `cerrada`. (`POST …/devolver-al-bot` y el motivo `bot` se retiraron el 2026-12-17.)
- **017-R10** `POST …/notas` guarda un apunte del equipo sobre la persona del chat; lo pueden hacer quienes tienen
  `chats:atender`, tengan o no el chat. `GET …/respuestas-rapidas` y `GET …/plantillas` (filtrable por línea) los leen quienes
  tienen `chats:ver`.
- **017-R11** Gerencia y Marketing (solo `chats:ver`) leen todo y reciben 403 al tomar, responder, pasar, resolver o
  anotar. Sin token, 401; una empresa o un chat que no son de quien pregunta, 404; una empresa suspendida se lee pero no admite
  cambios (409 `empresa_suspendida`). Cada negación queda en las trazas.
- **017-R12** (cambia el 2026-12-17: ya no es una ruta HTTP, sino el caso de uso interno `RecibirMensajes`) Se registra el mensaje entrante del contacto: busca o crea el contacto por teléfono con `contactos-api`, abre
  el chat si no hay uno abierto y guarda el mensaje. Es idempotente por `id_externo`: repetirlo no duplica nada. Antes de tocar contactos
  comprueba que el número sea una línea de WhatsApp de esa empresa: si no existe, es de otra empresa o es un canal de otra red
  (Facebook, Instagram), responde `LineaNoExiste` y no se crea nada, ni el contacto (2026-12-17, pedido por la revisión).
- ~~017-R13~~ **Retirado (2026-12-17, el chatbot va aparte).** El bot registra sus mensajes, pide el pase a humano (con motivo y resumen) y guarda la calificación.
- **017-R14** (cambia el 2026-12-17: sin ruta HTTP ni bot; la lee quien envíe por WhatsApp con `SalidaDeMensajes`, que trae la empresa y el número) Se lee la cola de salida con arriendo y tope (un mensaje arrendado no se entrega a otro lector hasta que
  vence el arriendo; tras 5 arriendos sin confirmar pasa a `fallido`) y confirma la entrega (`enviado`, `entregado`, `leido` o
  `fallido`). Una confirmación atrasada no retrocede el estado.
- ~~017-R15~~ **Retirado (2026-12-17, el chatbot va aparte).** La API del bot solo la usa la cuenta de servicio (rol de realm `bot`): una persona del equipo recibe 403 y la
  cuenta de servicio no sirve para las rutas del equipo (403). Todo lo que hace el bot queda en la auditoría con
  `actor_tipo = sistema`.
- **017-R16** Cada cambio (tomar, responder, pasar, resolver, anotar y la recepción de mensajes) deja su fila de auditoría en la
  misma transacción; si el cambio falla no queda fila y si la fila falla no se guarda el cambio. La consulta
  `GET …/auditoria` incluye las filas de este módulo.
- **017-R17** CQRS ligero: las consultas usan puertos de lectura y SQL directo, y la prueba de arquitectura vigila los
  archivos de consultas de `conversaciones` como los de los otros módulos.
- **017-R18** Cada ruta nueva tiene su tope de viajes a PostgreSQL en `apps/api/tests/sentencias.rs`.
- **017-R19** Las entradas hostiles (texto con comillas, `%`, `_`, caracteres de control, valores larguísimos, ids de otra
  empresa) se rechazan o se tratan como texto; nunca llegan al SQL sin parametrizar.
- **017-R20** `POST …/lineas` y `PATCH …/lineas/{l}` (con `version`) crean y editan un número: nombre, teléfono E.164 único,
  marca, responsable (una persona activa de la empresa con `chats:atender`), y usos (el `client_id` de su cuenta de servicio se retiró). `POST …/respuestas-rapidas` y `PATCH …/respuestas-rapidas/{r}`, y `POST …/plantillas` y `PATCH …/plantillas/{p}`, hacen
  lo mismo con sus textos. Todo exige `chats:administrar`; cada cambio deja su fila de auditoría. El `estado_meta` de una plantilla
  solo lo manda admin-plataforma y editar su texto, nombre, idioma o categoría la devuelve a `pendiente` (D12).
- ~~017-R21~~ **Retirado (2026-12-17, el chatbot va aparte).** Cada cuenta de servicio del bot pertenece a un solo número. Con el token de esa cuenta, el bot solo ve y escribe los
  chats, los mensajes y la cola de salida de ese número y de la empresa de ese número; cualquier otra empresa, chat, mensaje o
  línea es 404. Una cuenta con el rol `bot` que no está en ningún número no ve nada (404).
- **017-R22** `POST …/conversaciones/{c}/leido` marca el chat como leído hasta ahora (comando; `chats:atender`).
- **017-R23** `GET …/asesores` lista a las personas activas de la empresa con `chats:atender` (las que pueden recibir un pase).
- **017-R24** `POST …/mensajes/{m}/reenviar` vuelve a poner en la cola un mensaje `fallido`, solo quien tiene el chat (se vuelve a
  comprobar en la misma sentencia que lo reenvía) y, si es un texto, con la ventana de 24 h abierta y, si es una plantilla, mientras siga
  aprobada y sea del número del chat; un mensaje que no está `fallido` es 409.

## Escenarios de aceptación
1. **[017-A1]** Dado un número con responsable, cuando otra persona con `chats:atender` toma un chat suyo, entonces 403
   `sin_permiso` y el chat sigue en `esperando`; cuando lo toma el responsable, 200, estado `equipo` y asesor él.
2. **[017-A2]** Dado un número sin responsable, cuando cualquiera con `chats:atender` toma un chat `esperando`, entonces
   pasa a `equipo` con su asesor; con dos personas a la vez, una recibe 200 y la otra 409 (`chat_ocupado` o `conflicto_version`), y el
   chat queda con una sola asesora.
3. **[017-A3]** Dado un chat `equipo` de Ana, cuando Ana responde con texto dentro de la ventana, entonces 201, el mensaje es del
   equipo `desde = crm` y hay una fila `pendiente` en la cola de salida; cuando responde otra persona, 403.
4. **[017-A4]** Dado un chat cuyo último mensaje del contacto fue hace más de 24 h (o el contacto nunca escribió), cuando Ana
   manda texto, entonces 422 `ventana_cerrada` y no queda mensaje ni fila en la cola; cuando manda una plantilla aprobada
   del número, 201.
5. **[017-A5]** Dada una plantilla `pendiente` o `rechazada` por Meta, o de otro número, cuando Ana la manda, entonces 422
   `plantilla_no_disponible` y no queda nada.
6. **[017-A6]** Dado un chat de Ana, cuando Ana lo pasa a Luis con nota, entonces sigue en `equipo` con Luis como asesor y la
   nota queda en el pase; sin nota, 422; a sí misma, 422; a alguien sin `chats:atender` o fuera de la empresa, 422.
7. ~~017-A7~~ **Retirado (2026-12-17, el chatbot va aparte):** Dado un chat de Ana, cuando lo devuelve al bot, entonces pasa a `bot` sin asesor y deja un pase `bot`; cuando
   otra persona intenta devolverlo, 403.
8. **[017-A8]** Dado un chat de Ana, cuando lo resuelve con `inscrito`, entonces pasa a `cerrada` con su motivo y su fecha; con
   un motivo fuera de la lista, 422; cuando otra persona o Gerencia intenta resolverlo, 403.
9. **[017-A9]** Dados Gerencia y Marketing, cuando leen líneas, chats, respuestas rápidas y plantillas, entonces 200; cuando
   toman, responden, pasan, devuelven, resuelven o anotan, 403 y no cambia nada.
10. **[017-A10]** Dado un token ausente o inválido, entonces 401 en todas las rutas; un chat de la empresa B pedido con la ruta de la
    empresa A, 404; la empresa B sin ser su miembro, 404.
11. **[017-A11]** Dada una empresa suspendida, cuando se lee la bandeja, 200; cuando se toma o se responde, 409
    `empresa_suspendida`.
12. **[017-A12]** Dada una empresa con chats en cada estado, cuando se listan, entonces salen primero los `esperando`, luego
    `equipo` y `cerrada`, y dentro de cada uno el de mensaje más reciente primero; con `seccion=espera` solo los `esperando`.
13. **[017-A13]** Dados 5 chats, cuando se listan de a 2 con `despues`, entonces salen 2, 2 y 1, sin repetir ni saltar, y la última
    página no trae `siguiente`.
14. **[017-A14]** Dada la búsqueda `q=rosa`, `q=Ros` con tilde o mayúsculas y `q=654` (dígitos), entonces salen el chat de Rosa y el
    del teléfono que contiene `654`; `q=%`, `q=_` y `q='; DROP TABLE conversaciones.conversaciones; --` no devuelven todo ni
    rompen nada.
15. **[017-A15]** Dada una empresa con dos números, cuando se leen las líneas, entonces cada una trae su responsable y cuántos chats
    esperan, y filtrar por `linea` solo trae los de ese número.
16. **[017-A16]** Dado un chat con 120 mensajes, cuando se ve, entonces trae los 50 más nuevos en orden de lectura y un cursor
    `anteriores`; con ese cursor trae los 50 anteriores, sin repetir ni saltar.
17. **[017-A17]** Dado un chat, cuando se ve, entonces trae su último pase a la cola (si ya estaba guardado), las notas de la persona y los
    mensajes sin leer; ya no trae calificación.
18. **[017-A18]** Dada una nota con texto vacío o de más de 2000 caracteres, entonces 422; con texto válido, 201 y aparece en las
    notas de la persona en todos sus chats.
19. **[017-A19]** Dado un mensaje entrante con `id_externo` nuevo y un teléfono nuevo, cuando se registra con el caso de uso `RecibirMensajes` (sin ruta HTTP), entonces se crea el
    contacto (una vez), se abre un chat `esperando` y queda el mensaje; con el mismo `id_externo`, otra vez, responde lo mismo
    (`duplicado = true`) y hay un solo mensaje, un solo chat y un solo contacto; con 8 pedidos iguales a la vez, también. Seguridad: a un
    número que no existe, a uno de otra empresa y a un canal de Facebook no les llega nada, y no se crea el contacto.
20. **[017-A20]** Dado un chat `cerrada`, cuando el contacto escribe, entonces se abre un chat nuevo y el cerrado no cambia; todo chat
    nuevo, también el de tema `contratacion`, nace `esperando`.
21. ~~017-A21~~ **Retirado (2026-12-17, el chatbot va aparte):** Dado un chat en `bot`, cuando el bot pide el pase con motivo y resumen, entonces pasa a `esperando` y deja un pase
    `cola`; fuera de `bot`, 409 `estado_invalido`; sin motivo, 422.
22. ~~017-A22~~ **Retirado (2026-12-17, el chatbot va aparte):** Dado un chat, cuando el bot guarda su calificación, entonces el detalle trae la última; con una temperatura fuera de
    la lista, 422.
23. **[017-A23]** (cambia el 2026-12-17: sin ruta HTTP, lo lee `SalidaDeMensajes`) Dados dos mensajes en la cola de salida, cuando quien envía arrienda con tope 1, entonces recibe el más antiguo; cuando
    arrienda otra vez antes de que venza el arriendo, recibe el otro; vencido el arriendo, recibe el primero de nuevo; tras 5
    arriendos sin confirmar queda `fallido`.
24. **[017-A24]** (cambia el 2026-12-17: sin ruta HTTP, lo lee `SalidaDeMensajes`) Dado un mensaje arrendado, cuando quien envía confirma `enviado`, luego `entregado` y luego `leido`, entonces el mensaje
    avanza; una confirmación atrasada (`entregado` después de `leido`) responde 200 sin retroceder; `fallido` deja el mensaje
    fallido y fuera de la cola; un id externo roto, 422; uno repetido de otro mensaje, 409; un mensaje que no es del equipo, de otro número o de otra empresa, 404.
25. **[017-A25]** (cambia el 2026-12-17) Dada cualquiera de las rutas que tuvo el chatbot (`/v1/bot/…` y `…/devolver-al-bot`), cuando la llama una persona
    del equipo, admin-plataforma, una cuenta de servicio sin persona o nadie, entonces 404 (ya no existen); la cuenta de servicio sin persona
    no ve nada de la empresa en las rutas del equipo (404).
26. **[017-A26]** Dado un cambio del equipo o de la recepción de mensajes, entonces deja su fila en `conversaciones.auditoria` con `actor_tipo`
    `equipo` o `sistema`, qué cambió y el `x-request-id` (el de la recepción, sin pedido HTTP, no lo tiene); un cambio que falla no deja
    fila; lo de la recepción no guarda texto de mensajes ni teléfonos.
27. **[017-A27]** Dado un cliente directo de la base como `crm_app`, cuando lee `conversaciones.conversaciones` sin fijar empresa ve cero
    filas y con la empresa A no ve las de B; cuando intenta escribir una fila de B con la empresa A fijada, PostgreSQL la rechaza.
28. **[017-A28]** Dado `crm_app`, cuando intenta `DELETE` en cualquier tabla del módulo salvo `linea_usos`, o `UPDATE` en `auditoria`, `notas`,
    `calificaciones` o `conversacion_pases`, entonces PostgreSQL responde «permiso denegado» (42501); un `UPDATE` del contenido de
    un mensaje también.
29. **[017-A29]** Dado el catálogo de la base y el enum `kernel::Permiso`, entonces son iguales (catorce permisos) y cada rol base nace
    con los permisos de D3.
30. **[017-A30]** Dada una empresa creada antes de la migración 0008, cuando se aplica, entonces su Administrador tiene `chats:ver` y
    `chats:atender`, Atención al cliente y Coordinación de marketing los dos, y Gerencia y Marketing solo `chats:ver`.
31. **[017-A31]** Dado el código de consultas de `conversaciones`, cuando nombra una entidad, un puerto de escritura o SQL que escribe,
    la prueba de arquitectura falla.
32. **[017-A32]** Dada cada ruta nueva, entonces su número de viajes a PostgreSQL no pasa su tope.
33. **[017-A33]** Dado un pedido que nombra un chat, una plantilla o una persona de otra empresa (en la ruta o en el cuerpo), entonces
    responde 404 o 422 y no queda ninguna fila; y directo en la base, una clave foránea compuesta con `empresa_id` lo rechaza.
34. **[017-A34]** Dado un Administrador, cuando crea un número con nombre, teléfono, marca, responsable y usos, entonces 201 y aparece en
    `GET …/lineas` (sin `client_id`: ya no existe, A43); con un teléfono repetido, 409; con un teléfono sin `+`, 422; con un responsable que
    no atiende chats o es de otra empresa, 422; editarlo con una versión vieja es 409 `conflicto_version`.
35. **[017-A35]** Dados los demás roles (también Gerencia y Atención al cliente), cuando crean o editan números, plantillas o respuestas
    rápidas, entonces 403 y no cambia nada; sin token, 401; en una empresa ajena, 404.
36. **[017-A36]** Dado un Administrador, cuando crea y edita una respuesta rápida y una plantilla (con `estado_meta`), entonces quedan en
    sus listas; un nombre de plantilla repetido en el número es 409; una plantilla en un número de otra empresa es 422.
37. **[017-A37]** (cambia el 2026-12-17) Dados dos números de la misma empresa, cuando un contacto escribe al A y al B, entonces son dos chats, cada uno
    del número al que se escribió; el `id_externo` es único por número: el mismo id en el B es otro mensaje (y otro chat) y repetido en el A es un duplicado; un número
    que no es de la empresa no recibe nada (`LineaNoExiste`).
38. ~~017-A38~~ **Retirado (2026-12-17, el chatbot va aparte):** Dada la cuenta de A, cuando usa la ruta de una empresa que no es la de su número, entonces 404; una cuenta con el rol `bot`
    sin número, 404; una persona en la ruta del bot, 403.
39. **[017-A39]** Dado un chat con mensajes sin leer, cuando quien atiende lo marca leído, entonces `no_leidos` pasa a 0 y deja su fila de
    auditoría; quien solo ve recibe 403.
40. **[017-A40]** Dados un Administrador, una persona de Atención al cliente, una de Gerencia y una suspendida, cuando se lista `…/asesores`,
    entonces salen quienes tienen `chats:atender` y están activos.
41. **[017-A41]** Dado un mensaje `fallido` de un chat de Ana, cuando Ana lo reenvía, entonces vuelve a la cola `pendiente` sin estado de
    entrega; si no está `fallido`, 409; si el chat no es suyo, 403; un texto con la ventana cerrada, 422.
42. ~~017-A42~~ **Retirado (2026-12-17, el chatbot va aparte):** Dada la cuenta de A, cuando pide la cola de salida, entonces el bot ya no manda `telefono_linea`: la línea sale de su
    cuenta.

43. **[017-A43]** (cambia el 2026-12-17) Dado un número, cuando el Administrador o admin-plataforma manda un `client_id` al crear o editar,
    entonces se rechaza (el campo ya no existe), no se crea ni cambia nada y `GET …/lineas` no lo trae.
44. **[017-A44]** Dado un Administrador, cuando crea una plantilla, entonces nace `pendiente`; si manda `estado_meta` (al crear o al
    editar, solo o con otros cambios), 403 y nada cambia; admin-plataforma sí la aprueba.
45. **[017-A45]** Dada una plantilla `aprobada`, cuando se cambia su cuerpo, nombre, idioma o categoría (quien sea), entonces vuelve a
    `pendiente` y la auditoría anota el cambio de estado; con el mismo valor, sigue `aprobada`.
46. **[017-A46]** Dadas las cuentas de los números A y B de la misma empresa, cuando A registra un `id_externo` que ya usó B, entonces 201 (es
    un mensaje nuevo de A, sin 409 que revele lo de B) y B conserva el suyo; repetirlo en A es idempotente (200, `duplicado`); directo en
    la base, el mismo id en el mismo número da 23505 y un mensaje con un número distinto al de su chat, 23503. La migración 0002 rellena
    el número de los mensajes que ya existían y deja la seguridad por fila forzada.
47. ~~017-A47~~ **Retirado (2026-12-17, el chatbot va aparte):** Dado un `id_externo` que el bot ya registró en un chat, cuando lo manda otra vez para el mismo chat, entonces 200
    `duplicado`; para OTRO chat del mismo número, 409 `id_externo_repetido` (no se devuelve el mensaje del otro chat) y no se guarda nada.
48. **[017-A48]** Dados quien envía (que arrienda y confirma) y una persona que reenvía a la vez sobre los mismos mensajes, entonces nadie recibe un
    interbloqueo (40P01 → 503): la salida y el mensaje se bloquean siempre en el mismo orden (primero la salida). La prueba lo
    comprueba con un candado sostenido por la prueba (confirmar y reenviar esperan la salida sin tener el mensaje; arrendar tiene la
    salida mientras espera el mensaje) y con arrendar, confirmar y reenviar lanzados a la vez.
49. **[017-A49]** Dado un mensaje `fallido` de un chat de Ana, cuando el chat dejó de ser de Ana entre la lectura y el guardado, o el mensaje es una
    plantilla que ya no está aprobada (la editaron) o no es del número del chat, entonces no se reenvía: 422 `plantilla_no_disponible` por
    la API y, aunque el pedido llegue a la base, la misma sentencia lo rechaza (conflicto) y el mensaje sigue `fallido`.
50. **[017-A50]** Seguridad: dados el número de la empresa Y y el Administrador de la empresa X, cuando X da de alta un número con el
    teléfono de Y, entonces el Administrador recibe 409 `alta_no_disponible`, que no dice que
    existe en otra empresa, y no se crea nada; con un teléfono de su propia empresa, 409 `ya_existe`; admin-plataforma recibe 409
    `ya_existe_en_otra_empresa`. El teléfono de Y sigue siendo de Y y la auditoría de Y no cambia.
51. **[017-A51]** (nuevo, 2026-12-17) Seguridad: dada una base migrada hasta la 0005 con chats en `bot`, un chat cerrado con motivo `bot`, pases al `bot`,
    mensajes de `ia`, una calificación y números con `client_id` y marca en su línea, cuando se aplica la 0006, entonces los chats en `bot` pasan a `esperando`
    (con la versión subida), el motivo `bot` a `no_responde`, el pase al `bot` a `cola`, los mensajes de `ia` a `sistema` y la marca de la línea a su canal;
    la tabla `calificaciones`, `client_id`, la marca de la línea, la política `del_cliente_bot` y la función `linea_del_cliente` ya no existen; la base rechaza
    de nuevo lo retirado (23514); un chat nuevo nace `esperando`; la seguridad por fila queda forzada y `crm_app` no puede más que antes.

## Topes
- Texto de un mensaje: 1 a 4096 caracteres. Nota del equipo: 1 a 2000. Nota del pase: 1 a 500. `id_externo`: 1 a 200. Búsqueda `q`: hasta 100 caracteres.
- Páginas: `limite` de 1 a 100 (50 por defecto), también para los mensajes del detalle. Notas en el detalle: las 50 más nuevas.
  Respuestas rápidas y plantillas: hasta 200.
- Cola de salida: lote de 1 a 50 (20 por defecto), arriendo de 120 s, hasta 5 arriendos por mensaje.
- Viajes a PostgreSQL (`sentencias.rs`): reenviar 17: el bloqueo de la salida es un viaje más; un reenvío de plantilla suma además los 4
  de leerla. El detalle de un chat bajó de 15 a 14 sin la calificación.
- Cuerpo de un pedido: 64 KiB (el de toda la API).

## Terminado
`scripts/verificar.sh` en 0 (aceptación con estos ids, pruebas de seguridad demostradas fallando, `cargo audit` y `cargo deny`) y
`scripts/e2e.sh` en 0 con la sección «Chats» (un contacto escribe con el ejemplo `recibir_mensaje`), con revisor
de otro modelo y verificador independiente.

## Preguntas que siguen abiertas
1. **Nombre y teléfono del chat** se copian del contacto al abrir el chat y con cada mensaje entrante (para listar y buscar sin leer
   tablas de contactos). Si editan al contacto, el chat se actualiza con su siguiente mensaje. ¿Basta, o quieres un evento?
2. **Nombre de la persona.** `buscar_o_crear_por_telefono` crea el contacto sin nombre y el mensaje entrante no lo trae: el chat muestra
   el teléfono hasta que alguien nombre al contacto en el módulo de contactos.
3. **Marca.** Resuelta: la marca de un número es la de su canal (`canales.marca_id`, con clave foránea; spec 026). La columna de la línea se quitó el 2026-12-17.
4. **Estado de las plantillas.** Decidido (D12): hasta conectar Meta, solo admin-plataforma pone `estado_meta`; al sincronizar desde Meta, lo de Meta manda.
5. **`GET …/asesores`** usa la consulta de `usuarios-api` `ConsultaPersonas::con_permiso(empresa, Permiso::ChatsAtender)`, que vive en la rama
   `feature/usuarios-con-permiso` y de ahí se junta.

## Decisiones del agente por confirmar con el dueño
Las D-a, D-b y D-c hablaban del bot y de su API HTTP: retiradas el 2026-12-17 (D-b queda como regla del caso de uso de recepción: se registra lo que ya ocurrió, en cualquier estado del chat).
- **D-a.** `POST …/cola-salida/arrendar` es un `POST` (arrendar cambia la cola) con `?limite=`; la confirmación es
  `POST …/cola-salida/{mensaje}/confirmacion`.
- **D-b.** El bot registra siempre lo que ya ocurrió (un mensaje suyo o del contacto), en cualquier estado del chat: rechazarlo
  perdería un hecho. Solo `pedir el pase` exige estar en `bot`.
- **D-c.** `tomar` no escribe un pase (el pase es cuando el chat cambia de manos por decisión: bot → cola, persona → persona,
  persona → bot); el motivo del pase del bot queda visible aunque después alguien lo tome.
- **D-d.** Un mensaje del contacto que llega con la hora en el futuro (más de 5 minutos) se rechaza: de esa hora sale la ventana
  de 24 h.
- **D-e.** Las migraciones de chats van después de las de contactos; `canales`, `lineas_whatsapp`, `linea_usos`, `plantillas` y
  `respuestas_rapidas` quedan aquí solo con las columnas que chats usa; la app los escribe solo con `chats:administrar`.
- **D-f.** Un mensaje del equipo que el bot no confirma tras 5 arriendos queda `fallido` y sale de la cola.
