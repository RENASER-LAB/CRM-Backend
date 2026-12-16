# Spec 017 · Fase 3, pieza 2: chats (bandeja de conversaciones, sin bot)

**Estado:** decidida por el dueño el 2026-12-15 (plan «Fase 3» aprobado en un artifact,
https://claude.ai/artifact/PyGdBHwyLzHZYD51z5ttKj). **Rama:** `feature/fase-3-chats`, sobre `feature/fase-2-auditoria` y,
al existir, `feature/fase-3-contactos` (spec 015).

## Qué y por qué
Atención al cliente atiende hoy chats de prueba (`../crm-prototipo/src/modulos/conversaciones/`). Este módulo es la
**bandeja real**: los números de WhatsApp de la empresa, los chats de cada contacto, quién los tiene, qué se dijo y qué
sigue. El equipo toma un chat, responde, lo pasa a otra persona, lo devuelve al bot o lo resuelve; Gerencia lo lee.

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
- **D4:** los mensajes del equipo salen por una **cola de salida** que el bot externo lee por la API, envía y confirma.
- **D5:** la API del bot vive en `/v1/bot/empresas/{e}/…` y se autentica con una cuenta de servicio de Keycloak (cliente
  confidencial `bot-whatsapp`, rol de realm `bot`), validada por introspección como las sesiones de las personas.
- **D6:** el contacto lo pone el módulo `contactos` (spec 015) por su API pública `contactos-api`; aquí no se duplica nada
  suyo.

## Decisiones del dueño (2026-12-16)
- **D7:** un mensaje a un chat resuelto abre un chat nuevo, que entra con el bot (como ya estaba).
- **D8:** el Administrador da de alta y edita los números (línea, marca y responsable), las respuestas rápidas y las plantillas,
  con un permiso nuevo `chats:administrar` (solo el Administrador; migración usuarios 0008, también para las empresas que ya
  existen). Al conectar Meta, las plantillas se sincronizan desde allá.
- **D9:** la cuenta de servicio del bot es **por número**. Cada número de WhatsApp es de una marca de la empresa y tiene su
  propio cliente de Keycloak (`client_id`, guardado en `lineas_whatsapp`). Esa cuenta solo lee y escribe los chats y la cola de
  salida de su número: la empresa y la línea salen de la cuenta, no de la ruta; si la ruta trae otra empresa u otra línea, 404.
- **D10 (por defecto, decididas por el dueño):** pasar un chat a quien no es el responsable del número se permite, como en el
  frontend; `POST …/conversaciones/{c}/leido` marca el chat como leído; `GET …/asesores` trae solo a quienes tienen `chats:atender`
  y están activos; un mensaje `fallido` se reenvía con `POST …/mensajes/{m}/reenviar`; las notas siguen en `conversaciones.notas`
  por ahora; los adjuntos quedan para el módulo de archivos, en otra pieza; la marca del chat sale de la línea.

## Decisiones del dueño (2026-12-16, tras la primera revisión)
- **D11 (decidida):** la cuenta del bot (`client_id`) de un número la enlaza **solo admin-plataforma**, que es quien la crea en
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
  campo, sin el teléfono. El `client_id` (solo admin-plataforma, D11) y la edición reciben el mismo trato. El mismo código lo usan los
  canales de redes (spec 026, D7).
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
| `conversaciones` | cada chat con un contacto en un canal | `contacto_id`, `canal_id`, `tema` (`cliente`, `contratacion`), `estado` (`bot`, `esperando`, `equipo`, `cerrada`), `asesor_id`, `motivo_cierre` (`inscrito`, `no_interesa`, `no_responde`, `bot`), `leida_hasta`, `ultimo_mensaje_contacto_en`, `ultimo_mensaje_en`, `contacto_nombre` y `contacto_telefono` (copia para buscar y listar), `version`, `iniciada_en`, `cerrada_en` |
| `mensajes` | cada mensaje | `autor_tipo` (`contacto`, `equipo`, `ia`, `sistema`), `autor_id`, `desde` (`app`, `crm`), `plantilla_id`, `tipo` (`texto`, `imagen`, `audio`, `video`, `documento`, `plantilla`), `contenido`, `id_externo` (único por número), `canal_id` (el del chat), `estado_entrega` (`enviado`, `entregado`, `leido`, `fallido`), `enviado_en` |
| `salidas` | la cola de salida: un mensaje del equipo por fila | `estado` (`pendiente`, `arrendada`, `terminada`), `intentos`, `arrendada_hasta` |
| `conversacion_pases` | cada vez que el chat cambia de manos | `de_id`, `a_id`, `destino` (`persona`, `cola`, `bot`), `motivo`, `resumen` |
| `calificaciones` | qué tan cerca está de comprar, según la IA | `temperatura` (`caliente`, `tibio`, `frio`), `razon` |
| `notas` | apuntes del equipo sobre una persona | `contacto_id`, `conversacion_id`, `autor_id`, `texto` |
| `plantillas` | plantillas de WhatsApp aprobadas por Meta | `canal_id`, `nombre`, `idioma`, `categoria`, `cuerpo`, `estado_meta` |
| `respuestas_rapidas` | textos listos para el asesor | `titulo`, `texto` |
| `auditoria` | la forma común de la spec 013 | |

**Ciclo de un chat.** Nace en `bot` (en `esperando` si su tema es `contratacion`, que atiende el equipo y el bot no
responde). El bot pide el pase (`bot` → `esperando`); alguien lo toma (`esperando` o `bot` → `equipo`, con su asesor);
quien lo tiene lo pasa a otra persona (sigue en `equipo`), lo devuelve al bot (→ `bot`, sin asesor) o lo resuelve (→
`cerrada`, con motivo). Un mensaje del contacto a un chat cerrado abre un chat nuevo.

**Secciones de la bandeja** (igual que `seccionDe` del frontend): `espera` = `esperando`; `atendiendo` = `equipo`; `bot` =
`bot`; `resuelto` = `cerrada`. **Orden:** esperando, bot, equipo, cerrada; dentro de cada uno, el de mensaje más reciente primero.

**Ventana de 24 h.** El equipo escribe texto libre hasta 24 h después del último mensaje del contacto; pasado ese tiempo, o
si el contacto nunca escribió, solo puede mandar una plantilla aprobada del número del chat.

## Requisitos
- **017-R1** El módulo `conversaciones` tiene sus cinco crates, su esquema, su migración y su registro propio
  (`conversaciones._sqlx_migrations`). Todas las tablas llevan seguridad por fila con `FORCE` por `empresa_id`; `crm_app` no es
  dueño y no puede borrar (salvo los usos de un número, `linea_usos`, que el Administrador edita por D8 y quedan en la auditoría) ni tocar `auditoria`, `mensajes` (salvo `estado_entrega` e `id_externo`), `conversacion_pases`,
  `calificaciones` ni `notas`: solo agrega y lee.
- **017-R2** `chats:ver` y `chats:atender` entran al catálogo (`kernel::Permiso` y `usuarios.permisos`, que una prueba compara)
  y los roles base nacen con los permisos de D3. La migración 0008 de `usuarios` los da a los roles de las empresas que ya
  existen, el Administrador incluido.
- **017-R3** `GET …/lineas` lista los números de la empresa con su responsable, sus usos y cuántos chats esperan en cada uno.
- **017-R4** `GET …/conversaciones` lista por cursor (`despues`, `limite`) y filtra por línea (`linea`), sección (`seccion`) y
  búsqueda (`q`). La búsqueda con solo dígitos mira solo el teléfono; con otra cosa, el nombre sin distinguir mayúsculas ni
  tildes. Los caracteres especiales de `q` valen como texto, nunca como SQL ni como comodines. El orden es el del ciclo.
- **017-R5** `GET …/conversaciones/{c}` trae el chat con sus mensajes por página (los más nuevos primero en el cursor, cada
  página en orden de lectura), su pase del bot, la nota del último pase entre asesores, su calificación vigente, las notas de la
  persona y cuántos mensajes no ha leído el equipo.
- **017-R6** `POST …/tomar`: solo el responsable del número o, si el número no tiene responsable, cualquiera con
  `chats:atender`. El chat pasa a `equipo` con su asesor. Dos personas a la vez: una gana y la otra recibe 409.
- **017-R7** `POST …/mensajes` responde: solo quien tiene el chat (`equipo` y su asesor). Con la ventana cerrada solo admite
  una plantilla aprobada del número del chat. El mensaje y su fila en la cola de salida se guardan en una sola transacción.
- **017-R8** `POST …/pasar` pasa el chat a otra persona del equipo (con `chats:atender` y membresía activa) con una nota
  obligatoria; solo quien lo tiene y nunca a sí mismo.
- **017-R9** `POST …/devolver-al-bot` y `POST …/resolver`: solo quien tiene el chat. Resolver pide un motivo (`inscrito`,
  `no_interesa`, `no_responde` o `bot`) y deja el chat `cerrada`.
- **017-R10** `POST …/notas` guarda un apunte del equipo sobre la persona del chat; lo pueden hacer quienes tienen
  `chats:atender`, tengan o no el chat. `GET …/respuestas-rapidas` y `GET …/plantillas` (filtrable por línea) los leen quienes
  tienen `chats:ver`.
- **017-R11** Gerencia y Marketing (solo `chats:ver`) leen todo y reciben 403 al tomar, responder, pasar, devolver, resolver o
  anotar. Sin token, 401; una empresa o un chat que no son de quien pregunta, 404; una empresa suspendida se lee pero no admite
  cambios (409 `empresa_suspendida`). Cada negación queda en las trazas.
- **017-R12** El bot registra el mensaje entrante del contacto: busca o crea el contacto por teléfono con `contactos-api`, abre
  el chat si no hay uno abierto y guarda el mensaje. Es idempotente por `id_externo`: repetirlo no duplica nada.
- **017-R13** El bot registra sus mensajes, pide el pase a humano (con motivo y resumen) y guarda la calificación.
- **017-R14** El bot lee la cola de salida con arriendo y tope (un mensaje arrendado no se entrega a otro lector hasta que
  vence el arriendo; tras 5 arriendos sin confirmar pasa a `fallido`) y confirma la entrega (`enviado`, `entregado`, `leido` o
  `fallido`). Una confirmación atrasada no retrocede el estado.
- **017-R15** La API del bot solo la usa la cuenta de servicio (rol de realm `bot`): una persona del equipo recibe 403 y la
  cuenta de servicio no sirve para las rutas del equipo (403). Todo lo que hace el bot queda en la auditoría con
  `actor_tipo = sistema`.
- **017-R16** Cada cambio (tomar, responder, pasar, devolver, resolver, anotar y todo lo del bot) deja su fila de auditoría en la
  misma transacción; si el cambio falla no queda fila y si la fila falla no se guarda el cambio. La consulta
  `GET …/auditoria` incluye las filas de este módulo.
- **017-R17** CQRS ligero: las consultas usan puertos de lectura y SQL directo, y la prueba de arquitectura vigila los
  archivos de consultas de `conversaciones` como los de los otros módulos.
- **017-R18** Cada ruta nueva tiene su tope de viajes a PostgreSQL en `apps/api/tests/sentencias.rs`.
- **017-R19** Las entradas hostiles (texto con comillas, `%`, `_`, caracteres de control, valores larguísimos, ids de otra
  empresa) se rechazan o se tratan como texto; nunca llegan al SQL sin parametrizar.
- **017-R20** `POST …/lineas` y `PATCH …/lineas/{l}` (con `version`) crean y editan un número: nombre, teléfono E.164 único,
  marca, responsable (una persona activa de la empresa con `chats:atender`), usos y el `client_id` de su cuenta de servicio
  (único; solo lo manda admin-plataforma, D11). `POST …/respuestas-rapidas` y `PATCH …/respuestas-rapidas/{r}`, y `POST …/plantillas` y `PATCH …/plantillas/{p}`, hacen
  lo mismo con sus textos. Todo exige `chats:administrar`; cada cambio deja su fila de auditoría. El `estado_meta` de una plantilla
  solo lo manda admin-plataforma y editar su texto, nombre, idioma o categoría la devuelve a `pendiente` (D12).
- **017-R21** Cada cuenta de servicio del bot pertenece a un solo número. Con el token de esa cuenta, el bot solo ve y escribe los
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
2. **[017-A2]** Dado un número sin responsable, cuando cualquiera con `chats:atender` toma un chat `esperando` o `bot`, entonces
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
7. **[017-A7]** Dado un chat de Ana, cuando lo devuelve al bot, entonces pasa a `bot` sin asesor y deja un pase `bot`; cuando
   otra persona intenta devolverlo, 403.
8. **[017-A8]** Dado un chat de Ana, cuando lo resuelve con `inscrito`, entonces pasa a `cerrada` con su motivo y su fecha; con
   un motivo fuera de la lista, 422; cuando otra persona o Gerencia intenta resolverlo, 403.
9. **[017-A9]** Dados Gerencia y Marketing, cuando leen líneas, chats, respuestas rápidas y plantillas, entonces 200; cuando
   toman, responden, pasan, devuelven, resuelven o anotan, 403 y no cambia nada.
10. **[017-A10]** Dado un token ausente o inválido, entonces 401 en todas las rutas; un chat de la empresa B pedido con la ruta de la
    empresa A, 404; la empresa B sin ser su miembro, 404.
11. **[017-A11]** Dada una empresa suspendida, cuando se lee la bandeja, 200; cuando se toma o se responde, 409
    `empresa_suspendida`.
12. **[017-A12]** Dada una empresa con chats en cada estado, cuando se listan, entonces salen primero los `esperando`, luego `bot`,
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
17. **[017-A17]** Dado un chat, cuando se ve, entonces trae su pase del bot (motivo y resumen), su calificación vigente, las notas de
    la persona y los mensajes sin leer.
18. **[017-A18]** Dada una nota con texto vacío o de más de 2000 caracteres, entonces 422; con texto válido, 201 y aparece en las
    notas de la persona en todos sus chats.
19. **[017-A19]** Dado un mensaje entrante con `id_externo` nuevo y un teléfono nuevo, cuando el bot lo registra, entonces se crea el
    contacto (una vez), se abre un chat en `bot` y queda el mensaje; con el mismo `id_externo`, otra vez, responde lo mismo
    (200, `duplicado = true`) y hay un solo mensaje, un solo chat y un solo contacto; con 8 pedidos iguales a la vez, también.
20. **[017-A20]** Dado un chat `cerrada`, cuando el contacto escribe, entonces se abre un chat nuevo y el cerrado no cambia; un
    chat de tema `contratacion` nace en `esperando`.
21. **[017-A21]** Dado un chat en `bot`, cuando el bot pide el pase con motivo y resumen, entonces pasa a `esperando` y deja un pase
    `cola`; fuera de `bot`, 409 `estado_invalido`; sin motivo, 422.
22. **[017-A22]** Dado un chat, cuando el bot guarda su calificación, entonces el detalle trae la última; con una temperatura fuera de
    la lista, 422.
23. **[017-A23]** Dados dos mensajes en la cola de salida, cuando el bot arrienda con tope 1, entonces recibe el más antiguo; cuando
    arrienda otra vez antes de que venza el arriendo, recibe el otro; vencido el arriendo, recibe el primero de nuevo; tras 5
    arriendos sin confirmar queda `fallido`.
24. **[017-A24]** Dado un mensaje arrendado, cuando el bot confirma `enviado`, luego `entregado` y luego `leido`, entonces el mensaje
    avanza; una confirmación atrasada (`entregado` después de `leido`) responde 200 sin retroceder; `fallido` deja el mensaje
    fallido y fuera de la cola; un estado fuera de la lista, 422; un mensaje que no es del equipo o de otra empresa, 404.
25. **[017-A25]** Dada una persona del equipo con un token válido, cuando llama a una ruta del bot, entonces 403; dada la cuenta de
    servicio, cuando llama a una ruta del equipo, 403; sin token, 401 en las dos.
26. **[017-A26]** Dado un cambio del equipo o del bot, entonces deja su fila en `conversaciones.auditoria` con `actor_tipo` `equipo` o
    `sistema`, qué cambió y el `x-request-id`; un cambio que falla no deja fila; lo del bot no guarda texto de mensajes.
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
    `GET …/lineas` (sin `client_id`: lo enlaza admin-plataforma, A43); con un teléfono repetido, 409 (con un `client_id` repetido,
    409 para admin-plataforma); con un teléfono sin `+`, 422; con un responsable que
    no atiende chats o es de otra empresa, 422; editarlo con una versión vieja es 409 `conflicto_version`.
35. **[017-A35]** Dados los demás roles (también Gerencia y Atención al cliente), cuando crean o editan números, plantillas o respuestas
    rápidas, entonces 403 y no cambia nada; sin token, 401; en una empresa ajena, 404.
36. **[017-A36]** Dado un Administrador, cuando crea y edita una respuesta rápida y una plantilla (con `estado_meta`), entonces quedan en
    sus listas; un nombre de plantilla repetido en el número es 409; una plantilla en un número de otra empresa es 422.
37. **[017-A37]** Dadas dos cuentas de servicio para dos números de la misma empresa, cuando la de A registra un mensaje, entonces el chat es
    del número A; cuando intenta leer, calificar, pedir el pase, registrar un mensaje del bot o confirmar un mensaje de un chat del
    número B, entonces 404 y no cambia nada; su cola de salida solo trae mensajes de A.
38. **[017-A38]** Dada la cuenta de A, cuando usa la ruta de una empresa que no es la de su número, entonces 404; una cuenta con el rol `bot`
    sin número, 404; una persona en la ruta del bot, 403.
39. **[017-A39]** Dado un chat con mensajes sin leer, cuando quien atiende lo marca leído, entonces `no_leidos` pasa a 0 y deja su fila de
    auditoría; quien solo ve recibe 403.
40. **[017-A40]** Dados un Administrador, una persona de Atención al cliente, una de Gerencia y una suspendida, cuando se lista `…/asesores`,
    entonces salen quienes tienen `chats:atender` y están activos.
41. **[017-A41]** Dado un mensaje `fallido` de un chat de Ana, cuando Ana lo reenvía, entonces vuelve a la cola `pendiente` sin estado de
    entrega; si no está `fallido`, 409; si el chat no es suyo, 403; un texto con la ventana cerrada, 422.
42. **[017-A42]** Dada la cuenta de A, cuando pide la cola de salida, entonces el bot ya no manda `telefono_linea`: la línea sale de su
    cuenta.

43. **[017-A43]** Dados el Administrador de la empresa X y la cuenta del bot de la empresa Y, cuando el Administrador manda un `client_id`
    (el de Y, uno libre o `null`) al crear o editar un número, entonces 403 `sin_permiso` (no 409), no se crea ni cambia nada y la cuenta
    de Y sigue siendo de Y; admin-plataforma sí lo enlaza, y con uno repetido recibe 409 `ya_existe`.
44. **[017-A44]** Dado un Administrador, cuando crea una plantilla, entonces nace `pendiente`; si manda `estado_meta` (al crear o al
    editar, solo o con otros cambios), 403 y nada cambia; admin-plataforma sí la aprueba.
45. **[017-A45]** Dada una plantilla `aprobada`, cuando se cambia su cuerpo, nombre, idioma o categoría (quien sea), entonces vuelve a
    `pendiente` y la auditoría anota el cambio de estado; con el mismo valor, sigue `aprobada`.
46. **[017-A46]** Dadas las cuentas de los números A y B de la misma empresa, cuando A registra un `id_externo` que ya usó B, entonces 201 (es
    un mensaje nuevo de A, sin 409 que revele lo de B) y B conserva el suyo; repetirlo en A es idempotente (200, `duplicado`); directo en
    la base, el mismo id en el mismo número da 23505 y un mensaje con un número distinto al de su chat, 23503. La migración 0002 rellena
    el número de los mensajes que ya existían y deja la seguridad por fila forzada.
47. **[017-A47]** Dado un `id_externo` que el bot ya registró en un chat, cuando lo manda otra vez para el mismo chat, entonces 200
    `duplicado`; para OTRO chat del mismo número, 409 `id_externo_repetido` (no se devuelve el mensaje del otro chat) y no se guarda nada.
48. **[017-A48]** Dados el bot que arrienda y confirma y una persona que reenvía a la vez sobre los mismos mensajes, entonces nadie recibe un
    interbloqueo (40P01 → 503): la salida y el mensaje se bloquean siempre en el mismo orden (primero la salida). La prueba lo
    comprueba con un candado sostenido por la prueba (confirmar y reenviar esperan la salida sin tener el mensaje; arrendar tiene la
    salida mientras espera el mensaje) y con arrendar, confirmar y reenviar lanzados a la vez.
49. **[017-A49]** Dado un mensaje `fallido` de un chat de Ana, cuando el chat dejó de ser de Ana entre la lectura y el guardado, o el mensaje es una
    plantilla que ya no está aprobada (la editaron) o no es del número del chat, entonces no se reenvía: 422 `plantilla_no_disponible` por
    la API y, aunque el pedido llegue a la base, la misma sentencia lo rechaza (conflicto) y el mensaje sigue `fallido`.
50. **[017-A50]** Seguridad: dados el número de la empresa Y y el Administrador de la empresa X, cuando X da de alta un número con el
    teléfono de Y (o un `client_id`, siendo admin-plataforma), entonces el Administrador recibe 409 `alta_no_disponible`, que no dice que
    existe en otra empresa, y no se crea nada; con un teléfono de su propia empresa, 409 `ya_existe`; admin-plataforma recibe 409
    `ya_existe_en_otra_empresa`. El teléfono de Y sigue siendo de Y y la auditoría de Y no cambia.

## Topes
- Texto de un mensaje: 1 a 4096 caracteres. Nota del equipo: 1 a 2000. Nota del pase: 1 a 500. Motivo del pase del bot: 1 a 500;
  resumen: hasta 2000. Razón de la calificación: 1 a 1000. `id_externo`: 1 a 200. Búsqueda `q`: hasta 100 caracteres.
- Páginas: `limite` de 1 a 100 (50 por defecto), también para los mensajes del detalle. Notas en el detalle: las 50 más nuevas.
  Respuestas rápidas y plantillas: hasta 200.
- Cola de salida: lote de 1 a 50 (20 por defecto), arriendo de 120 s, hasta 5 arriendos por mensaje.
- Viajes a PostgreSQL (`sentencias.rs`): confirmar la entrega 9 (era 8) y reenviar 17 (era 16): el bloqueo de la salida es un viaje más; un
  reenvío de plantilla suma además los 4 de leerla.
- Cuerpo de un pedido: 64 KiB (el de toda la API).

## Terminado
`scripts/verificar.sh` en 0 (aceptación con estos ids, pruebas de seguridad demostradas fallando, `cargo audit` y `cargo deny`) y
`scripts/e2e.sh` en 0 con la sección «Chats» (el bot de prueba pide su token con `client_credentials` a Keycloak), con revisor
de otro modelo y verificador independiente.

## Preguntas que siguen abiertas
1. **Nombre y teléfono del chat** se copian del contacto al abrir el chat y con cada mensaje entrante (para listar y buscar sin leer
   tablas de contactos). Si editan al contacto, el chat se actualiza con su siguiente mensaje. ¿Basta, o quieres un evento?
2. **Nombre de la persona.** `buscar_o_crear_por_telefono` crea el contacto sin nombre y el bot no puede mandarlo: el chat muestra
   el teléfono hasta que alguien nombre al contacto en el módulo de contactos.
3. **Marca.** `marca_id` de la línea es un `uuid` sin clave foránea: la tabla `marcas` todavía no está en `main`. Se agrega la clave
   cuando exista.
4. **Estado de las plantillas.** Decidido (D12): hasta conectar Meta, solo admin-plataforma pone `estado_meta`; al sincronizar desde Meta, lo de Meta manda.
5. **`GET …/asesores`** usa la consulta de `usuarios-api` `ConsultaPersonas::con_permiso(empresa, Permiso::ChatsAtender)`, que vive en la rama
   `feature/usuarios-con-permiso` y de ahí se junta.

## Decisiones del agente por confirmar con el dueño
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
