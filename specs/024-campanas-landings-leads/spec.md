# 024 · Campañas, landings y leads de anuncios

**Pedido por:** el dueño (vía la sesión «crm backend», 2026-12-16) · **Estado:** BORRADOR, con preguntas abiertas para el
dueño (al final) · **Rama:** `feature/spec-024-campanas-leads` · Sin código hasta que el dueño apruebe el plan en un artifact
y conteste las preguntas marcadas como bloqueantes.

## Qué y por qué
Hoy una persona que ve un anuncio de Renaser llega por tres caminos y el CRM no sabe de cuál:
1. la **landing** de una campaña (formulario corto o cuestionario);
2. el **formulario instantáneo de Meta** (la persona deja sus datos sin salir de Instagram o Facebook);
3. el **clic a WhatsApp** (la persona escribe al número desde el anuncio).

El frontend (`../crm-prototipo`) ya tiene la pantalla de **Campañas** (Coordinación arma y publica; Gerencia la ve; Marketing
solo usa las publicadas para «Captar leads»), con la landing de seis pasos, y la bandeja de **Seguimiento** que muestra el
origen de cada lead. Todo con datos de prueba. Esta spec reemplaza esos datos por reales y suma lo que el frontend todavía no
tiene: **recibir** a esas personas, sin sesión, desde la web pública y desde los avisos (webhooks) de Meta, y entregarlas al módulo
de **seguimiento** como lead y oportunidad, con la campaña, la publicación y el canal de los que llegaron.

Qué pone cada pieza (tablas del diseño aprobado `docs/bd/modelo.txt`):
- **campañas**: `campanas`, `landings`, `landing_pasos` y `formulario_preguntas`;
- **cuentas que anuncian**: `integraciones` y `cuentas_anuncios` (solo lo que la campaña necesita; conectar con Meta de verdad
  queda fuera);
- **recepción**: `webhooks_recibidos` (avisos tal como llegan, sin procesar dos veces);
- **leads**: `leads` y `lead_respuestas` **ya existen en el esquema de seguimiento** (spec 018); esta spec **no escribe en ellos**:
  pide una API pública a seguimiento (en `plan.md`, sección 7).
- `eventos_salida`: **no aplica** aquí (pregunta 16).

## Lo ya escrito (fuentes; no se inventó ninguna regla)
**Diseño aprobado**
- `docs/bd/modelo.txt:36` (`integraciones`), `:39` (`cuentas_anuncios`), `:42` (`canales`), `:61` (`leads`), `:65`
  (`lead_respuestas`), `:117` (`campanas`), `:120` (`landings`), `:123` (`landing_pasos`), `:126` (`formulario_preguntas`),
  `:216` (`webhooks_recibidos`), `:220` (`eventos_salida`); SQL en `docs/bd/bd.sql:112`, `:128`, `:140`, `:206`, `:222`,
  `:430`, `:449`, `:458`, `:466`, `:829`, `:841`.
- `campanas.codigo` es único **global** («va en el enlace propio»; `bd.sql:430-446`); `campanas.producto_id` es obligatorio y su
  marca sale del producto (`modelo.txt:117`); `frase` es lo que la persona escribe en WhatsApp.
- `leads` guarda `campana_id`, `publicacion_id` y `canal_id` (los tres opcionales), `origen` (`landing`, `formulario_meta`,
  `clic_whatsapp`, `whatsapp`, `importacion`), `id_externo` («para avisarle a Meta si compró») y `datos_originales` (la foto del
  formulario tal como llegó, para revisar un reclamo); únicos `(empresa_id, origen, id_externo)` (`modelo.txt:61-64`).
- `webhooks_recibidos` es global (`G`): `proveedor`, `id_externo`, `empresa_id` vacío hasta saber de quién es, `contenido` (copia
  exacta), `procesado_en`, `error`; único `(proveedor, id_externo)` (`modelo.txt:216-219`).
- `integraciones.secreto_ref` dice dónde está el token; «el token nunca va en la base» (`modelo.txt:36-38`).

**Frontend (reglas ya probadas, `scripts/probar-contenido.mjs`)**
- Los seis pasos de la landing, en orden, cada uno se desbloquea al terminar el anterior: `pagina`, `revision`, `medicion`,
  `enlace`, `aprobar`, `comprobar` (`src/modulos/contenido/campanas.ts:7-14`, `marcarPaso` `:21`, `tipos.ts` `PasoLanding`).
- Qué falta para publicar (`campanas.ts:30-45`): cuenta que anuncia elegida y **conectada**, nombre, fecha, sede (o enlace si es
  virtual), cupos > 0, frase de WhatsApp, titular, conversación del bot sin problemas y los seis pasos hechos.
- Lo publicado no se edita; los pasos y el estado solo cambian por sus acciones (`estado-campanas.ts:8-21`).
- Una pieza de «Captar leads» solo lleva a una campaña publicada, de un evento que no ha pasado y de su misma cuenta
  (`campanas.ts:54-69`, `campanasVigentes` `:71`).
- Registro: `formulario` o `cuestionario`, que «sirve de filtro» (`tipos.ts:153-154`, `ajustes-landing.tsx:23`); la previa
  anuncia «3 preguntas cortas» (`previa-landing.tsx:88`).
- La campaña tiene hoy fecha, sede, precio, cupos y quién dirige (`tipos.ts:124-165`); en el diseño eso vive en producto y
  fechas del evento (spec 020).
- Quién puede qué: Coordinación «arma y publica» las campañas (`vista-campanas.tsx:3`); Gerencia reutiliza la misma vista
  (`app/(panel)/campanas/page.tsx`); Marketing las usa publicadas; **el Administrador conecta las cuentas**
  (`compartido/canales.ts:7`).
- Seguimiento muestra de cada lead su origen (`landing`, `formulario-meta`, `clic-whatsapp`) y el **nombre de la campaña**
  (`src/modulos/seguimiento/tipos.ts:5` y `:33`, `consultas.ts:46-47`).

**Cómo atribuye hoy n8n** (`/home/ricardo/Documentos/N8NPublicaciones`, solo lectura)
- El enlace que se publica es siempre un contador propio `/webhook/r?c=<código>` que redirige: a la landing con `utm_source`,
  `utm_medium`, `utm_campaign`, `utm_content` y `c`, o a `wa.me` con el texto «… (c:<código>)» (`scripts/build_workflows.py`,
  WF-26: `:7000-7040`; WF-27: `:7111-7166`; código de 8 caracteres del alfabeto `[0-9a-hjkmnp-tv-z]`, regex en `:7113-7125`).
- El contador cuenta clics sin IP (cookie de visitante), descarta robots por el agente de usuario y devuelve 404 si el código no
  existe (WF-27).
- WF-20 (`:3513-3560`) recibe el lead que informa el bot (`ref_code`, teléfono, nombre, ciudad, interés, consentimiento, origen)
  y lo reenvía al CRM; **n8n no recibe formularios de Meta**: WF-13A (`:5615`) solo lee métricas de anuncios con `ads_read`, y
  no tiene `ads_management`.
- WF-28 (`:7167-7230`) trae el embudo por variante (registros, pidió entrada, confirmados, asistieron).
- Spec 007 de n8n (`specs/007-flyer-destino-cuentas/spec.md:10-25`): el chatbot del CRM de entonces reconocía el origen solo por
  el texto del mensaje (`(c:xxxxxxxx)` o «vengo de Instagram»); nadie contaba clics.

**En este repo**
- `modules/seguimiento/outbound/migrations/0001_seguimiento.sql:1-60` ya crea `leads` y `lead_respuestas` con `campana_id`,
  `publicacion_id`, `canal_id` y `pregunta_id` **sin clave foránea** («cuando existan, una migración nueva agrega cada clave
  foránea»). La spec 018 lo deja anotado: «el nombre de la campaña vive en el módulo de campañas, que no existe todavía»
  (`specs/018-seguimiento/spec.md`, «Preguntas que siguen abiertas», 2).
- `seguimiento-api` hoy solo ofrece `RegistrarInteraccionDelBot` (`modules/seguimiento/api/src/lib.rs`); crear una oportunidad
  acepta solo el `origen` (`application/src/ports/inbound/comandos.rs:15`), sin campaña, publicación ni canal.
- `publicaciones.campana_id` (`modules/publicaciones/outbound/migrations/0001_publicaciones.sql:9-25`) también espera la
  clave foránea a `campanas`; `publicaciones.codigo` existe pero **nada lo genera todavía** y `publicaciones-api` está vacía.
- `contactos-api` ofrece `BuscarOCrearContacto` (solo teléfono E.164) y `ConsultaContactos`; no expone el consentimiento
  (`modules/contactos/api/src/lib.rs:62-98`).
- Chats (spec 017, rama `feature/fase-3-chats`, sin fusionar): «no hay webhook de Meta»; el bot es externo (Python), con rol
  `bot`; «la pieza de Meta lo usará directo».
- Crates ya en `Cargo.lock` pero **no** como dependencia directa: `hmac` 0.13.0, `sha2` 0.11.3, `subtle` 2.6.1, `hex` 0.4.3 y
  `aws-lc-rs` 1.20.0 (los trae `sqlx`/`lettre`). Ninguno está en `stack-tecnologico.md`.

**Documentación oficial de Meta consultada (2026-12-16)**
- Webhooks: la verificación es un `GET` con `hub.mode=subscribe`, `hub.challenge` y `hub.verify_token`, y se responde con el
  `hub.challenge`; cada aviso lleva `X-Hub-Signature-256: sha256=…`, un SHA-256 del cuerpo con el **App Secret**; hay que
  responder `200` y Meta reintenta hasta 36 horas, así que el servidor debe deduplicar
  (https://developers.facebook.com/docs/graph-api/webhooks/getting-started).
- `leadgen`: el aviso trae `leadgen_id`, `page_id`, `form_id`, `adgroup_id`, `ad_id` y `created_time`, **no** los datos de la
  persona; esos se piden aparte con el `leadgen_id` (guía «Lead Ads Retrieval»)
  (https://developers.facebook.com/docs/graph-api/webhooks/getting-started/webhooks-for-leadgen).
- WhatsApp: el `wa_id` llega solo con dígitos (sin `+`) y puede faltar el número (identificador de usuario); el objeto de
  origen del anuncio (`referral`) **no se pudo confirmar** en la página consultada: se lee en la referencia oficial antes de
  escribir código (`no-inventar.md`).

## Alcance (propuesto)
**Dentro:** campañas con su landing, pasos y preguntas; cuentas que anuncian (lectura y alta manual); landing pública sin sesión
que registra a la persona; receptor de webhooks de Meta (verificación, firma, idempotencia) que guarda cada aviso y lo procesa
en segundo plano; leads de formulario de Meta y de clic a WhatsApp; API pública de seguimiento para recibirlos; todo probado
con Meta simulado en local.

**Fuera:** conectar de verdad con Meta o TikTok (OAuth, token BISU); generar la página con IA; el contador de clics `/r?c=`;
avisarle a Meta que la persona compró; leer métricas de anuncios; el bot, su conversación y su flujo (`flujo_versiones`); recibir
y guardar los **mensajes** de WhatsApp (los usa Chats); pasarelas de pago; eventos y productos (spec 020).

## Requisitos
1. **[024-R1]** Módulos `campanas`, `anuncios`, `webhooks` y `captacion` (propuesta de `plan.md`, sección 2), cada uno con sus cinco
   crates (o los que necesite), esquema propio con registro propio de migraciones de SQLx (ARCH-04), seguridad por fila con `FORCE`
   por `empresa_id` salvo `webhooks_recibidos` (global en el diseño) y los dos índices globales propuestos (pregunta 3), `crm_app` sin `DELETE` ni dueño, CQRS ligero (§8) y comentarios por
   función.
2. **[024-R2]** Crear, listar, ver y editar una campaña: nombre, producto, fecha del evento (opcional), cuenta que anuncia, frase
   de WhatsApp, fechas de inicio y fin; el servidor genera su `codigo` único global; su marca sale del producto; editar exige
   `version` (409 si es vieja); solo se edita en `borrador`.
3. **[024-R3]** Cada campaña tiene su landing: titular, descripción y `registro` (`formulario` o `cuestionario`); con
   cuestionario, sus `formulario_preguntas` (orden único, `tipo` texto, opción o número, obligatoria o no).
4. **[024-R4]** Los seis pasos de la landing se completan **en orden** y cada uno guarda quién y cuándo; saltarse uno es 409. No
   se puede completar un paso de una campaña publicada.
5. **[024-R5]** Publicar una campaña exige lo que exige el frontend (`faltaParaPublicar`): cuenta conectada, nombre, titular,
   frase y los seis pasos, más lo que el dueño decida para fecha, sede y cupos (preguntas 1 y 6). Al publicar queda en `publicada`,
   deja de editarse y su `codigo` queda disponible para la landing pública. Terminar una campaña la pasa a `terminada` y la
   landing deja de aceptar registros.
6. **[024-R6]** Cuentas que anuncian: listar las de la empresa con su estado; con `anuncios:manejar`, registrar una (plataforma,
   nombre, id externo y referencia al secreto) y cambiar su estado. El token no se guarda en la base ni sale en ninguna respuesta.
7. **[024-R7]** `GET` público de la landing por `codigo`, sin sesión: devuelve solo lo que la página necesita (titular,
   descripción, registro, preguntas y los datos públicos del evento). Una campaña en borrador, terminada, de empresa suspendida o
   inexistente responde 404 igual (no revela cuál).
8. **[024-R8]** `POST` público del registro: valida los campos (nombre, teléfono E.164 y las respuestas del cuestionario),
   entrega el lead a seguimiento por su API y responde siempre lo mismo haya o no una persona ya registrada. Repetir el mismo
   pedido no duplica el lead ni la oportunidad. Los datos del formulario se guardan como llegaron en `datos_originales`.
9. **[024-R9]** Anti-spam de la landing con lo aprobado por el dueño (pregunta 4): tamaño máximo del cuerpo, tope de pedidos a la
   vez, campo trampa y tope por campaña y ventana de tiempo; nada de esto bloquea a una persona real que se registra una vez.
10. **[024-R10]** Receptor de webhooks de Meta: el `GET` de verificación devuelve el `hub.challenge` solo si el
    `hub.verify_token` coincide; el `POST` exige la firma `X-Hub-Signature-256` válida sobre el cuerpo **exacto** (sin firma
    o con firma mala, 401 y nada se guarda ni se procesa); la comparación es de tiempo constante y con un crate aprobado
    (pregunta 2); responde 200 rápido sin esperar el procesamiento.
11. **[024-R11]** Idempotencia: cada aviso se guarda una sola vez por `(proveedor, id_externo)`; el mismo aviso repetido (Meta
    reintenta hasta 36 horas), también a la vez, responde 200 y no se procesa de nuevo. Se guarda la copia exacta de lo recibido.
12. **[024-R12]** Un trabajador supervisado, acotado y con apagado ordenado (ARCH-07) procesa los avisos pendientes: marca
    `procesado_en` o deja `error` (sin secretos ni datos personales) y reintenta con espera creciente y tope. Una empresa
    suspendida no admite cambios: el aviso queda con error `empresa_suspendida`.
13. **[024-R13]** Lead de formulario de Meta: con el `leadgen_id` el servicio pide los datos de la persona a Meta (token de la
    integración), los entrega a seguimiento con origen `formulario_meta`, `id_externo` = `leadgen_id` y la campaña que corresponda
    al formulario o al anuncio (pregunta 12). Si no hay campaña, el lead entra **sin atribuir** y queda anotado para revisar.
14. **[024-R14]** Lead de clic a WhatsApp: según lo que decida el dueño (pregunta 13), el aviso o el reporte del bot con el origen
    del anuncio entra a seguimiento con origen `clic_whatsapp`, la campaña y, si existe, la publicación.
15. **[024-R15]** Atribución: cada lead lleva `campana_id`, `publicacion_id` y `canal_id` cuando se conocen; la publicación sale
    del parámetro `c` del enlace propio solo cuando `publicaciones-api` sepa resolver su código (pregunta 14); un código
    desconocido no rompe el registro.
16. **[024-R16]** Seguimiento recibe cada lead por **una** API pública (`RegistrarLeadDeAnuncio`, `plan.md` sección 7): crea el
    contacto, el lead, sus respuestas, la oportunidad con su cadencia y su auditoría en una transacción **suya**. `campanas`,
    `anuncios` y `captacion` no escriben ni leen tablas de seguimiento ni de contactos.
17. **[024-R17]** Un contacto con una oportunidad abierta en esa marca no recibe otra: el lead nuevo se liga a la existente
    (regla D8 de la spec 018, sin 409 para quien manda el lead).
18. **[024-R18]** Seguimiento muestra el nombre de la campaña de cada lead por `campanas-api` (lectura por lotes, hasta 200) y
    la pantalla de campañas muestra cuántos leads trajo cada una por una consulta de seguimiento (pregunta 15).
19. **[024-R19]** Permisos nuevos al final de `kernel::Permiso` (pregunta 5): ver, manejar y publicar campañas, y ver y manejar
    cuentas que anuncian; los roles base nacen con ellos y una migración de `usuarios` los da a las empresas que ya existen.
    Sin token, 401; sin permiso, 403; lo de otra empresa, 404; cada negación queda en las trazas.
20. **[024-R20]** Aislamiento: una empresa no ve ni escribe lo de otra, tampoco directo en la base. Las tablas globales
    (`webhooks_recibidos` y, si el dueño aprueba la pregunta 3, el índice público de códigos y el de cuentas externas) solo guardan identificadores y la empresa a la que
    pertenecen, sin datos personales.
21. **[024-R21]** Cada comando con sesión (crear, editar, paso, publicar, terminar, cuenta) deja su fila de auditoría en la misma
    transacción; lo que llega por la landing o por Meta deja la de seguimiento, con actor `sistema`.
22. **[024-R22]** Entradas hostiles (comillas, `%`, `_`, caracteres de control, textos larguísimos, JSON mal formado o enorme,
    firma mal formada) se rechazan o se tratan como texto; nada llega al SQL sin parametrizar; no se registran teléfonos,
    nombres, tokens ni el App Secret.
23. **[024-R23]** Cada ruta nueva tiene su tope de viajes a PostgreSQL en `apps/api/tests/sentencias.rs` y entra al contrato
    OpenAPI (`docs/api/openapi.json`, con su prueba de contrato).
24. **[024-R24]** Todo se prueba en local con **Meta simulado** (servicio falso de la Graph API y avisos firmados con un App Secret
    de prueba); ninguna prueba toca cuentas, tokens ni números reales de Meta.

## Escenarios de aceptación
1. **[024-A1]** Dada Coordinación, cuando crea una campaña con su producto y su cuenta, entonces 201 con `Location`, estado
   `borrador`, versión 1 y un `codigo` único de 8 caracteres; con un producto de otra empresa, 422.
2. **[024-A2]** Dada una campaña en versión 1, cuando se edita con `version: 1`, entonces queda en la 2; con la 1 otra vez, 409
   `conflicto_version`; una publicada no se edita (409 `campana_publicada`).
3. **[024-A3]** Dada una landing con cuestionario, cuando se guardan tres preguntas, entonces salen en su orden; un orden repetido
   es 422; una pregunta de tipo opción sin opciones es 422 (si el dueño aprueba las opciones, pregunta 9).
4. **[024-A4]** Dados los seis pasos, cuando se completa el tercero sin el segundo, entonces 409 `paso_fuera_de_orden`; en orden,
   cada uno guarda quién y cuándo; repetir un paso ya hecho no cambia la hora.
5. **[024-A5]** Dada una campaña incompleta, cuando se intenta publicar, entonces 409 `falta_para_publicar` con el primer motivo
   en el orden del frontend (cuenta, nombre, …, paso); con todo listo y una cuenta **desconectada**, el motivo es la cuenta.
6. **[024-A6]** Dada una campaña lista, cuando Coordinación la publica, entonces queda `publicada`, su `codigo` aparece en el
   índice público y `GET` de la landing responde 200; cuando se termina, el mismo `GET` responde 404.
7. **[024-A7]** Dado Marketing, cuando intenta crear o publicar una campaña, entonces 403; cuando la lista, ve las de su empresa;
   Gerencia y el Administrador según lo que decida la pregunta 5.
8. **[024-A8]** Dado un `codigo` en borrador, terminado, desconocido o de una empresa suspendida, cuando se pide la landing,
   entonces el mismo 404 con el mismo cuerpo, sin distinguir «no existe» de «no está publicada».
9. **[024-A9]** Dada una landing publicada con formulario, cuando una persona manda nombre y teléfono `+51987654321`, entonces 202;
   seguimiento tiene el lead con origen `landing`, esa campaña, su oportunidad en `nuevo` con cuatro tareas, y `datos_originales`
   trae el formulario tal como llegó.
10. **[024-A10]** Dado el mismo registro enviado dos veces (también a la vez), entonces un solo lead y una sola oportunidad, y las
    dos respuestas son idénticas.
11. **[024-A11]** Dado un contacto con una oportunidad abierta en esa marca, cuando se registra por otra campaña de la misma marca,
    entonces el lead nuevo se liga a la oportunidad existente y no se crea otra; con otra marca, sí se crea.
12. **[024-A12]** Dada una landing con cuestionario, cuando falta una respuesta obligatoria, entonces 422 con la pregunta; con
    todas, quedan en `lead_respuestas`; una respuesta a una pregunta de otra campaña es 422.
13. **[024-A13]** Dados cuerpo de 1 MB, teléfono `12345`, nombre de 100 000 caracteres, campo trampa lleno o JSON mal formado,
    entonces 413 o 422 y no queda lead; el campo trampa lleno responde igual que un éxito pero no crea nada (si el dueño lo aprueba).
14. **[024-A14]** Dado el tope por campaña y ventana superado, cuando llega otro registro, entonces 429 con `Retry-After`; otra
    campaña no se ve afectada.
15. **[024-A15]** Dado el `GET` de verificación de Meta con el token correcto, entonces 200 con exactamente el `hub.challenge`; con
    token malo o sin `hub.mode=subscribe`, 403 y sin eco del reto.
16. **[024-A16]** Dado un aviso firmado con el App Secret de prueba, cuando llega por `POST`, entonces 200 y una fila en
    `webhooks_recibidos` con la copia exacta; sin cabecera de firma, con firma de otro secreto, o con el cuerpo alterado un byte,
    401 y ninguna fila; con `sha256=` de largo o formato malo, 401.
17. **[024-A17]** Dado el mismo aviso enviado cinco veces a la vez, entonces una sola fila, cinco 200 y un solo procesamiento.
18. **[024-A18]** Dado un aviso `leadgen` de una página y formulario conocidos, cuando el trabajador lo procesa contra la Graph API
    simulada, entonces seguimiento tiene el lead con origen `formulario_meta`, `id_externo` = `leadgen_id`, los datos de la
    persona, la campaña del formulario y `procesado_en`; la fila de `webhooks_recibidos` queda con la empresa.
19. **[024-A19]** Dado un `leadgen` cuyo formulario no está ligado a ninguna campaña, entonces el lead entra sin campaña y queda
    anotado «sin atribuir»; no se pierde ni se inventa una campaña.
20. **[024-A20]** Dada la Graph API simulada caída o con 500, cuando se procesa un `leadgen`, entonces el aviso queda sin
    `procesado_en`, con `error` genérico y reintento con espera creciente; al volver, se procesa una sola vez; tras el tope, queda
    en error y se ve en el registro sin datos personales.
21. **[024-A21]** Dado un aviso de una página que no es de ninguna empresa, entonces se guarda con `empresa_id` vacío, no se
    procesa, queda con error `sin_empresa` y no se mezcla con otra empresa.
22. **[024-A22]** Dado un aviso de WhatsApp con origen de anuncio (según la pregunta 13), cuando se procesa, entonces seguimiento
    tiene el lead con origen `clic_whatsapp`, la campaña y, si el número no viene, el contacto por su identificador de WhatsApp
    sin inventar un teléfono.
23. **[024-A23]** Dada una empresa suspendida, cuando llega su `leadgen` firmado, entonces se guarda y queda con error
    `empresa_suspendida`; seguimiento no recibe nada.
24. **[024-A24]** Dada una campaña con leads, cuando seguimiento muestra la bandeja, entonces cada lead trae el nombre de su campaña
    (una sola lectura por lotes, no una por lead); un id de campaña de otra empresa no devuelve nombre.
25. **[024-A25]** Dado un cliente directo de la base como `crm_app`, cuando lee `campanas` sin fijar empresa ve cero filas, con la
    empresa A no ve las de B y no puede escribir una de B; `DELETE` en cualquier tabla y `UPDATE` en la auditoría dan 42501.
26. **[024-A26]** Dado un `crm_app`, cuando lee los dos índices globales, entonces solo ve identificadores (código o id externo y
    empresa), nunca nombres, teléfonos ni contenido de avisos.
27. **[024-A27]** Dado el catálogo de la base y el enum `kernel::Permiso`, entonces son iguales, los roles base nacen con el reparto
    aprobado y una empresa creada antes de la migración queda igual al aplicarla.
28. **[024-A28]** Dado un cambio con sesión, entonces deja su fila de auditoría con quién, qué cambió y el `x-request-id`; si
    falla, no queda fila, y si la fila falla (disparador de prueba) el cambio no se guarda.
29. **[024-A29]** Dado el código de consultas de cada módulo nuevo, cuando nombra una entidad, un puerto de escritura o SQL que
    escribe, la prueba de arquitectura falla; y `architecture-tests` falla si `campanas`, `anuncios`, `webhooks` o `captacion`
    forman un ciclo o tocan tablas ajenas.
30. **[024-A30]** Dada cada ruta nueva, entonces su número de viajes a PostgreSQL no pasa su tope y está en el contrato OpenAPI.
31. **[024-A31]** Dado el registro de la aplicación tras todos los escenarios, entonces no contiene teléfonos, nombres, tokens, el
    App Secret, el `hub.verify_token` ni el cuerpo de un aviso.

## Criterios de éxito
1. `scripts/verificar.sh` en 0: dominio, casos de uso con dobles, integración con PostgreSQL 18 (RLS rota a propósito, `GRANT`,
   firma mala, idempotencia a la vez), aceptación con estos ids, seguridad, arquitectura, `cargo audit` y `cargo deny`.
2. `scripts/e2e.sh` en 0 con la sección «Campañas y leads»: crear y publicar una campaña, registrarse por la landing, recibir un
   `leadgen` y un aviso de WhatsApp firmados contra el servicio real y una Graph API **falsa** local, y ver el lead con su
   campaña en la bandeja de seguimiento. Sin cuentas, tokens ni números reales de Meta.
3. Revisión con otro modelo y verificador independiente en «ok».

## Por aclarar con el dueño (no se inventó ninguna regla)
Cada una con opciones y la recomendada primero. **Bloquean el código:** 1, 2, 3, 5, 12 y 13. El resto puede decidirse al
aprobar el plan.

1. **Productos y eventos (spec 020) y los datos del evento de la campaña.** El diseño exige `producto_id` en cada campaña y deja
   fecha, sede, precio y cupos en el producto y sus fechas; el frontend los edita dentro de la campaña. ¿Cómo se ordenan?
   - **(a) Recomendada:** 024 empieza cuando `ventas` y `eventos` (spec 020) estén en `main`; la campaña usa `producto_id` y
     `fecha_evento_id` con clave foránea real, y fecha, sede, precio y cupos se leen de ahí.
   - (b) 024 va antes: `producto_id` y `fecha_evento_id` sin clave foránea (como hizo seguimiento) hasta que lleguen; la regla de
     publicar no pide fecha, sede ni cupos.
   - (c) La campaña guarda sus propios datos de evento (se aparta del diseño aprobado).
2. **Verificar la firma de Meta: ¿con qué crate?** `no-inventar.md` prohíbe escribir criptografía a mano y ninguno está
   aprobado. Hace falta un HMAC-SHA-256 con comparación de tiempo constante (y decodificar el hexadecimal de la cabecera).
   - **(a) Recomendada:** `hmac` 0.13.0 + `sha2` 0.11.3 (RustCrypto, MIT o Apache-2.0, https://docs.rs/hmac/0.13.0) y `hex`
     0.4.3, **que ya están en `Cargo.lock`** por `sqlx`; solo pasan a dependencia directa. La comparación es
     `Mac::verify_slice` (`digest-0.11.3/src/mac.rs:58`), de tiempo constante.
   - (b) `aws-lc-rs` 1.20.0 (ya en `Cargo.lock` por `lettre`/rustls; ISC y Apache-2.0): un solo crate, pero `deny.toml` y su
     API son otra lectura, y igual hace falta decodificar el hexadecimal.
   - (c) No verificar la firma: **descartada**; cualquiera podría inventar leads.
3. **Landing pública sin sesión: ¿cómo se sabe de qué empresa es?** Las tablas tienen seguridad por fila y el `FORCE` incluye al
   dueño de la tabla, así que sin empresa fijada no se ve nada.
   - **(a) Recomendada:** una tabla global mínima `campanas.codigos_publicos (codigo, empresa_id, campana_id)` que se escribe al
     publicar y se borra al terminar; el `GET` busca ahí y recién entonces fija la empresa. No guarda datos personales. Suma una
     tabla al diseño aprobado. Igual para ubicar la empresa de un aviso de Meta (`page_id` o cuenta): un índice global de
     `(plataforma, id_externo)` en `anuncios`.
   - (b) El enlace lleva el slug de la empresa (`/l/{slug}/{codigo}`); sin tablas globales, pero cambia el enlace del frontend y
     el que ya usan los anuncios.
4. **Anti-spam de la landing (y números).** Sin crates nuevos se puede: tope de pedidos a la vez (semáforo de Tokio), tamaño
   máximo del cuerpo, campo trampa y un tope por campaña y ventana de tiempo contado en la base. Un límite por IP o un CAPTCHA
   necesitan algo más.
   - **(a) Recomendada:** lo de arriba, sin crates; los números iniciales se proponen en el plan (cuerpo 16 KB, 5 pedidos
     simultáneos por campaña, 60 registros por minuto por campaña) y se ajustan por configuración. **Hay que confirmar los
     números.**
   - (b) Además, límite por IP: pide un crate de límites (p. ej. `tower_governor`) y saber la IP real detrás del proxy.
   - (c) Además, CAPTCHA de un tercero (Turnstile o reCAPTCHA): servicio externo, políticas de datos del tercero.
5. **Quién arma y quién publica (permisos).** El frontend dice que Coordinación arma y publica, Gerencia ve la misma pantalla,
   Marketing usa las publicadas y el Administrador conecta las cuentas.
   - **(a) Recomendada:** `campanas:ver` (Gerencia, Marketing, Coordinación, Administrador), `campanas:manejar` (armar,
     editar y completar pasos: Coordinación y Administrador), `campanas:publicar` (publicar y terminar: Coordinación y
     Administrador), `anuncios:ver` (Gerencia, Coordinación, Administrador) y `anuncios:manejar` (Administrador). Atención al
     cliente no ve campañas. Todo ajustable por el Administrador (fase 2).
   - (b) Igual, pero Gerencia también arma y publica (como si «reutilizar la vista» incluyera editar).
   - (c) Un solo permiso `campanas:manejar` para armar y publicar (sin la llave aparte de publicar).
6. **Qué se exige para publicar.** El frontend exige conversación del bot sin problemas (el bot y su flujo son de otro módulo) y
   fecha, sede y cupos de la campaña.
   - **(a) Recomendada:** publicar exige cuenta conectada, nombre, titular, frase y los seis pasos; la fecha, la sede y los
     cupos se exigen **sobre el producto y la fecha del evento** (si la pregunta 1 es (a)); la condición del bot queda como
     gancho (no se exige) hasta que exista el módulo del bot.
   - (b) Exigir también el bot ya: no se puede, el módulo no existe.
7. **Pasos de la landing y la página.** Los seis pasos hoy los hace una simulación del generador con IA («≈ 3 USD, 4 min»).
   - **(a) Recomendada:** el backend no genera ni aloja la página: la dibuja el frontend con los datos que sirve la API; cada paso
     lo marca a mano alguien con `campanas:manejar` (en orden, con quién y cuándo), y el servidor no comprueba Pixel ni visitas
     (no puede). «Comprobar» es una marca manual, tras abrir la previa con sesión.
   - (b) Además, una inscripción de prueba real que pase por el flujo y se descarte (pide una marca `es_prueba` en seguimiento).
   - (c) El backend genera la página con IA: otra spec, con su costo y su visto bueno.
8. **Consentimiento en la landing.** `contactos` guarda el consentimiento con su historial, pero su API pública no lo expone.
   - **(a) Recomendada:** el formulario exige aceptar recibir mensajes (finalidad y canal los define el dueño) y se registra en
     contactos; para eso se le pide a la sesión «crm backend» un `RegistrarConsentimiento` en `contactos-api`.
   - (b) Sin casilla: el consentimiento se pide después, en el chat.
   - (c) Casilla opcional (no bloquea el registro).
9. **Cuestionario: opciones y filtro.** `formulario_preguntas.tipo` incluye «opción», pero el diseño no tiene dónde guardar las
   opciones; y el frontend dice que el cuestionario «sirve de filtro» sin decir cómo.
   - **(a) Recomendada:** se suma `opciones` (lista de textos, solo si el tipo es opción) y **el cuestionario no descarta a
     nadie**: guarda las respuestas y el lead entra; filtrar lo hace el equipo al ver las respuestas.
   - (b) Además, reglas de descarte (qué respuesta descarta): hay que escribirlas, el plan no las inventa.
   - (c) Quitar el tipo «opción» del alcance.
10. **Campos del formulario y el teléfono.** El contacto exige teléfono en E.164 con `+` («no se asume ningún país»).
    - **(a) Recomendada:** el formulario pide nombre y teléfono (la landing de Next.js ofrece un selector de país con +51
      por defecto); el correo no se pide; la API exige E.164 y rechaza lo demás con 422.
    - (b) La API acepta 9 dígitos y supone +51: cambia una regla de contactos.
    - (c) Pedir también correo y ciudad (campos nuevos en `datos_originales`).
11. **Qué se hace con el lead y quién lo atiende.**
    - **(a) Recomendada:** la oportunidad nace sin asesor y la toma quien maneja (regla por defecto de la spec 018); la marca sale
      de la campaña y el producto, de la campaña.
    - (b) Reparto automático entre Atención al cliente (turnos): regla nueva que hay que escribir.
12. **Cómo se liga un formulario de Meta a una campaña.** El aviso trae `form_id`, `page_id`, `ad_id` y `adgroup_id`, pero
    `campanas` solo tiene `id_externo` (la campaña en Meta) y ninguno de esos ids.
    - **(a) Recomendada:** una tabla pequeña `campanas.campana_formularios_meta (campana_id, form_id, page_id)` que llena
      Coordinación al armar la campaña; sin ella, el lead entra «sin atribuir» (A19). Suma una tabla al diseño.
    - (b) Averiguar la campaña con una consulta a la Graph API del anuncio (`ad_id`): pide el permiso `ads_read` y más
      llamadas a Meta, y hay que leer la referencia oficial.
    - (c) Atribuir solo a mano, en el CRM, después.
13. **Clic a WhatsApp: ¿cómo llega al CRM?** Meta manda un solo webhook por aplicación y Chats también lo necesitará para los
    mensajes; el dueño pidió «clics a WhatsApp» y «webhooks de Meta simulados».
    - **(a) Recomendada:** el receptor `webhooks` es común y despacha cada aviso a quien lo procesa; 024 procesa solo la
      **atribución** (el origen del anuncio del primer mensaje) y Chats procesa los mensajes cuando exista su pieza de Meta;
      se coordina con la sesión «crm backend». Hay que leer en la referencia oficial el objeto del origen del anuncio antes de
      escribir código. Si el número no viene (solo el identificador de WhatsApp), se pide a contactos un
      `BuscarOCrearContactoPorWhatsapp`.
    - (b) Solo por el bot externo (rol `bot`): el bot reconoce la `frase` o el `(c:código)` y reporta el lead por una ruta
      autenticada; no hay webhook de WhatsApp en esta spec.
    - (c) Las dos.
14. **Publicación del lead (el parámetro `c`).** El enlace propio lleva el código de la publicación, pero `publicaciones.codigo`
    no lo genera nadie todavía y `publicaciones-api` está vacía.
    - **(a) Recomendada:** el código `c` se guarda en `datos_originales` y la publicación se liga cuando `publicaciones-api` ofrezca
      `por_codigo` (se le pide a quien lleve ese módulo); mientras tanto `publicacion_id` queda vacío.
    - (b) Esta spec agrega `por_codigo` y la generación del código a `publicaciones`: toca un módulo ajeno.
15. **Cuántos leads trajo cada campaña.** La pantalla de campañas muestra «registros» por cuenta y campaña.
    - **(a) Recomendada:** `seguimiento-api` ofrece una consulta por lotes `ResumenDeLeadsPorCampana` (cantidad por campaña y por
      origen) y `campanas` la usa para su listado, sin leer tablas de seguimiento.
    - (b) Por ahora sin conteos (el frontend los calcula de las publicaciones, como hoy).
16. **`eventos_salida` y avisarle a Meta que la persona compró.** El diseño los guarda para eso y para «pago aprobado confirma la
    inscripción» (spec 020).
    - **(a) Recomendada:** fuera de esta spec; no se crea `eventos_salida` (la arquitectura no tiene eventos por ahora, §8).
      Avisar a Meta es otra spec, con su visto bueno.
    - (b) Incluir la cola `eventos_salida` y su trabajador, sin enviar nada real.
17. **Contador de clics `/r?c=` (WF-27).** El diseño no tiene tabla de clics; hoy los cuenta n8n.
    - **(a) Recomendada:** fuera; se trata en una spec aparte (tabla de clics, privacidad y robots) cuando se apague ese flujo.
    - (b) Incluirlo: ruta pública de redirección con el mismo contador sin IP.
18. **`webhooks_recibidos`: retención y datos personales.** La copia exacta de un aviso de WhatsApp lleva teléfono y texto.
    - **(a) Recomendada:** se guarda la copia exacta (como pide el diseño) solo si el aviso está firmado; la tabla no tiene
      lectura por HTTP; un trabajador borra los avisos ya procesados pasados 90 días (**el número lo confirma el dueño**).
    - (b) Guardar solo los identificadores y el tipo, sin el contenido (rompe «copia exacta para revisar un reclamo»).
    - (c) Guardar sin límite de tiempo.
19. **Cuántos módulos.** El plan propone cuatro (`campanas`, `anuncios`, `webhooks`, `captacion`) para evitar ciclos y que un
    receptor común sirva también a Niubiz y Hotmart después.
    - **(a) Recomendada:** los cuatro.
    - (b) Tres: `anuncios` se une a `campanas`.
    - (c) Dos: `campanas` y `captacion` (con `webhooks` dentro; Niubiz tendría que depender de `captacion`).
20. **Secretos de Meta.** El App Secret y el `hub.verify_token` son de la aplicación, no de cada empresa; el token de cada
    empresa lo nombra `integraciones.secreto_ref`.
    - **(a) Recomendada:** el App Secret y el verify token van en variables de entorno (`config::Config`), y `secreto_ref` apunta
      a una variable o archivo local mientras no haya gestor de secretos; el gestor para producción se decide antes de
      desplegar y no está en esta spec.
    - (b) Decidir ahora el gestor de secretos.
