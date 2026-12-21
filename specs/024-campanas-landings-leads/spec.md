# 024 · Campañas, landings y leads de anuncios: migración a Rust del CRM de campañas y del generador de landings

**Pedido por:** el dueño (vía la sesión «crm backend», 2026-12-16) · **Estado:** aclarada y plan aprobado por el
dueño el 2026-12-16 (sus 24 respuestas están en «Aclarado», al final); **la §4 del plan se rehízo por la regla de tablas del mismo día y el dueño ya contestó sus cinco excepciones (X1 a X5); la pregunta 30 (el registro parcial) también quedó contestada: opción (b)** · **Rama:** `feature/spec-024-campanas-leads` · El código
espera a que la fase 5 (`ventas` y `eventos`, spec 020) esté en `main`.

## Qué y por qué
Hoy Renaser capta personas con un sistema que hizo su compañero en `~/Documentos/CRM/renaser-crm` (copia de referencia:
`main` 96d36777, 4 dic 2026), en dos mitades:
1. **El lado CRM (Java):** campañas, el registro de quien llega (`intake`), los seis pasos de cada landing, la revisión con
   hallazgos, la medición del Pixel de Meta y la atribución.
2. **El generador (`landing-service/`, Node):** un servicio que arma la landing de un evento con IA sobre un kit fijo de 21
   componentes (Astro), la revisa con un navegador (Playwright, axe), pasa un QA visual con IA y la empaqueta en un zip.

Esta spec **migra las dos mitades a Rust, tal como funcionan hoy**, aplicando la arquitectura del nuevo backend y mejorando lo que
el dueño pidió. No es una spec nueva de producto: cada regla sale de la fuente que se cita (nada se inventa). Reemplaza el
borrador anterior, que solo recibía leads y no generaba ni revisaba la página.

## Lo decidido por el dueño (2026-12-16): es ley, no se vuelve a preguntar
1. **Se migra todo, tal como hoy:** el lado CRM y el generador (kit, diseño con IA, revisión de embudo, cuestionario, pago,
   Pixel y peso, QA visual y empaquetado). Se aplica la arquitectura del nuevo backend y se mejora donde se pueda.
2. **Una landing por campaña** (el diseño aprobado: `landings` con clave `(empresa_id, campana_id)`): **sin variantes**. Versiones
   del sitio solo si hacen falta para no perder la página aprobada al regenerar: eso se pregunta (pregunta 8).
3. **Mejoras que entran:** (a) el cuestionario llega al servidor y **el servidor recalcula `calificado` y el puntaje**;
   (b) **un solo receptor de registro** (hoy hay dos guiones y dos contratos); (c) **roles por empresa con OIDC y permisos**
   (hoy hay un `basic_auth` compartido) y **tope de pedidos** en lo público; (d) **Lead Ads y Conversions API de Meta, simulados
   en local**.
4. **Las páginas empaquetadas se guardan en el módulo `archivos`** (disco local; S3 o R2 después).
5. **La IA corre con la suscripción de ChatGPT del dueño:** texto por Rig y imágenes por el puente `chatgpt`, como el agente de
   publicaciones (spec 012: `modules/ia`, `ServicioIa`). No se usa la clave de pago por su cuenta.

## Reparto con la otra sesión («crm backend»; acordado, no se duplica)
- **Seguimiento** (la hace ella; **firma real** en la rama `feature/registro-landing`, commit `bb19809`, spec 027, todavía en revisión): `seguimiento_api::RegistrarDesdeLanding::registrar(empresa, RegistroLanding) ->
  Result<LeadRegistrado, ErrorRegistro>`. `RegistroLanding { id_externo, via: ViaLead { Landing, FormularioMeta }, marca_id, campana_id: Option, producto_id: Option<Uuid>, codigo_campana: Option, nombre, telefono (E.164), correo,
  consentimiento: ConsentimientoLanding { version (1 a 40), texto (1 a 2 000), ip: Option<IpAddr>, otorgado, cubre: Vec<CoberturaConsentimiento> }, origen: OrigenLanding { utm_source, utm_medium, utm_campaign, utm_content, utm_term,
  ctwa_clid, fbclid, fbp, fbc }, respuestas: Vec<RespuestaLanding { pregunta_id, valores: Vec<String> }>, calificado: Option<bool>, puntaje: Option<i32>, completo: bool }`. `LeadRegistrado { contacto, lead, oportunidad, resultado:
  ResultadoRegistro { Creado { completo }, Completado, SinCambios } }` (con `quedo_completo()`). `ErrorRegistro`: `SinConsentimiento`, `DatoInvalido { campo }`, `EmpresaNoDisponible`, `IdExternoDeOtroRegistro` y `Almacen`
  (**ya no existen `Suprimido` ni `Retirado`**). La cobertura del consentimiento usa los tipos de `kernel` (`FinalidadConsentimiento`, `CanalConsentimiento`, `CoberturaConsentimiento`). Ella hace el contacto, el consentimiento, el lead,
  la oportunidad y la cadencia, e **idempotente por `(empresa, vía, id_externo)`**. **No comprueba `campana_id` ni `producto_id`: los valida nuestro receptor antes de llamar** (la campaña es de la empresa, está publicada, y su
  producto y marca salen de la propia campaña, nunca del cuerpo del pedido) y, cuando existan las claves foráneas, también la base.
- **Chats:** `conversaciones_api::EncolarPlantilla::encolar(empresa, marca, telefono, plantilla, variables)` para la confirmación
  por WhatsApp (queda en cola sin salir hasta que se conecte WhatsApp; la 024 no depende de `/v1/bot`, de `client_id`, del estado «bot» ni de las calificaciones). El origen `(c:código)` de `wa.me` es de chats.
  **Los interesados son de seguimiento, sin tablas nuevas y sin API todavía:** la 024 no depende de ellos; quien deja sus datos y no termina es un lead con `completo = false` (R26).
- **Fase 5 (agente principal, spec 020, módulos `ventas` y `eventos`):** inscripción, QR por día y `REGISTRO_CERRADO`. El
  receptor llama primero a `RegistrarDesdeLanding` y después a la inscripción de eventos. **Esta spec empieza cuando `ventas`
  y `eventos` estén en `main`.**
- **La «marca de prueba» del paso 6 la filtra el receptor:** esa inscripción nunca llega a seguimiento.

## Lo que se migra (fuentes; mapa rápido)
| Pieza de hoy | Dónde está hoy (renaser-crm) | Qué pasa aquí |
|---|---|---|
| Campañas, código público, estados | `src/main/java/.../campanas/{dominio,aplicacion}`, `V17__campanas.sql` | módulo `campanas`; **sin variantes** |
| Los seis pasos y «Publicada» | `PasosDeLanding.java`, `V65__landing_por_pasos.sql`, `specs/Done/033-landings-por-pasos` | `campanas` (pasos, comprobaciones, marca de prueba) |
| Revisión y hallazgos (fechas, formulario, campos, día de campaña, IA) | `campanas/revision/*`, tablas `campana_revision` y `campana_hallazgo` | `campanas` (revisión de una página subida o generada) |
| Montaje de una página subida (Systeme.io) | `campanas/montaje/*` | `campanas` (montaje sin reserializar) |
| Medición del Pixel, etapas y lectura de Meta | `campanas/medicion/*`, `V36`, `V51` | `campanas` (etapas) y `anuncios` (Pixel, lectura de Meta) |
| Atribución y embudo de campaña | `AtribucionCampanas`, `EmbudoCampanas`, `campana_atribucion` | `campanas` (atribución) |
| Registro (`POST /api/intake`) y consentimiento | `intake/*`, `ConsentimientoLanding.java` | **un solo receptor** en `captacion`, que entrega a seguimiento |
| Servir `/l/<código>/…` y dominio propio | `LandingPublicaController`, `Sitios.java`, `V52`, `V55` | `campanas` (sirve el zip guardado en `archivos`) |
| Contratos del generador (brief, evento, marca, embudo, cuestionario, registro) | `landing-service/contratos/src/*.ts` | tipos de dominio con `serde` en `generador` y `campanas` |
| Kit de 21 componentes y su JS de navegador | `landing-service/sitio/src/kit/*` | plantillas (pregunta 1) y JS plano de navegador (pregunta 6) |
| Agente de diseño (Codex SDK, `gpt-6.1-sol`, prompt de 250 líneas) | `agente/src/{disenar,prompt,permisos,guardia}.ts`, `prompt-sistema.md` | arnés por rondas con `ServicioIa` (plan §5) |
| Revisión con Playwright y axe, QA visual | `agente/src/revisar/*`, `qa-visual.ts` | controles en Rust; el navegador, pregunta 3 |
| Medios, referencias, molde, fotos al estilo del molde | `medios.ts`, `referencias.ts`, `fuentes.ts`, `animaciones.ts`, `fotos-molde.ts` | `generador` (preguntas 3, 5 y 9) |
| Empaquetado y versiones | `exportar.ts`, `versiones.ts`, `sitio/scripts/exportar.ts` | zip en `archivos` (pregunta 5) |
| Panel (asistente, cola, editor visual, fotos con IA, cuestionario con IA) | `landing-service/panel/*` | rutas con sesión; la pantalla es del frontend (`../crm-prototipo`) |

Lo que **no** se migra (queda fuera): la bienvenida del bot, los playbooks y el flyer de campaña (`campanas/{bienvenida,flyer}`;
son de chats y publicaciones), la pasarela de pago, la tabla `interes_mensaje`/`interesado_landing` (seguimiento), el
contador `/r?c=` (pregunta 18) y habilitar un dominio desde el CRM (la spec 034 de renaser-crm nunca se escribió).

## Alcance
**Dentro:** campañas con una landing, su cuestionario, sus pasos y sus versiones; el generador completo con IA y el kit; la
revisión con navegador y el QA visual; la subida de una página hecha afuera (Systeme.io) con su revisión y montaje; servir la
landing; la medición del Pixel y la atribución; el receptor único de registro con recálculo en el servidor; el receptor de
webhooks de Meta con Lead Ads; la Conversions API, ambos **simulados en local**; permisos por rol y tope de pedidos; todo
probado en los cinco tipos.

**Fuera:** conectar de verdad con Meta o TikTok (OAuth, token de larga duración); cualquier prueba con servicios reales de Meta
o con la cuenta real de ChatGPT sin preguntarle antes al dueño; la pasarela de pago real; el envío de WhatsApp real.

## Requisitos
**Estructura y seguridad**
1. **024-R1** Cinco módulos (`anuncios`, `campanas`, `generador`, `webhooks`, `captacion`; pregunta 20), cada uno con los crates de `arquitectura.md` §3 que necesite; esquema propio con
   registro propio de migraciones (ARCH-04; `captacion` no tiene tablas), seguridad por fila con `FORCE` por `empresa_id` (salvo `webhooks_recibidos`, global en el diseño), `crm_app` sin
   `DELETE` ni dueño de la tabla, CQRS ligero (§8) y comentario por función.
2. **024-R2** Permisos por rol y por empresa con OIDC (sustituyen el `basic_auth` compartido del panel y de `/api/admin`): ver,
   armar y publicar campañas, pedir diseño con IA, y ver y manejar cuentas que anuncian (pregunta 14). Sin token, 401; sin
   permiso, 403; lo de otra empresa, 404; cada negación queda en las trazas. Los permisos van al final de `kernel::Permiso`
   (migración 0013 de `usuarios`, reservada).
3. **024-R3** Aislamiento: una empresa no ve ni escribe lo de otra, tampoco directo en la base. Las tablas globales solo
   guardan identificadores y la empresa a la que pertenecen, sin datos personales.
4. **024-R4** Cada comando con sesión deja su fila de auditoría en la misma transacción; lo que llega por la landing o por
   Meta deja la de seguimiento, con actor `sistema`. No se guardan nombres, teléfonos, textos de formularios ni tokens.

**Campañas y su landing (una por campaña)**
5. **024-R5** Crear, listar, ver y editar una campaña: nombre, producto, fecha del evento (opcional), cuenta que anuncia,
   frase de WhatsApp, inicio y fin. El servidor genera su `codigo` único global (8 caracteres, alfabeto `0-9a-hjkmnp-tv-z` de
   `CodigoPublico`); la marca sale del producto; editar exige `version` (409 si es vieja); los datos de la campaña solo se editan en `borrador` (el cuestionario sigue la regla de R7, también en una campaña publicada).
6. **024-R6** Una landing por campaña: titular, descripción, modo de registro (`formulario` corto o `cuestionario`), su plan de entrada (el producto de la campaña con su link de pago opcional; **una sola entrada por landing**: si un evento necesita VIP, es otro producto con su campaña), su Pixel (el de la cuenta que anuncia, o uno de los de su marca) y sus etapas del embudo (hasta 7), y su dirección (el link del CRM `/l/<código>/` o un dominio propio
   con una ruta; el par es único). **Sin variantes.**
7. **024-R7** Cuestionario con las reglas de hoy (`contratos/src/cuestionario.ts`): pasos con preguntas de diez tipos (`nombre`, `email`, `whatsapp`, `texto_corto`, `texto_largo`,
   `opcion_unica`, `opcion_multiple`, `sesion`, `consentimiento`, `palabra_clave`); el paso 1 pide nombre y WhatsApp (y la casilla de consentimiento, R38); una opción puede **descalificar** y sumar **puntos**; hay un
   **puntaje mínimo** y un interruptor de **filtro**. **No hay versiones del cuestionario, y la edición de una pregunta depende del estado de la campaña, no de si tiene respuestas:** en `borrador` se edita
   **en su sitio**; **desde que la campaña se publica por primera vez**, toda edición **retira** la pregunta (`retirada_en`) **y crea otra fila**, siempre. La retirada deja de salir y de exigirse, y sus respuestas
   se siguen calificando con su definición. Publicar y editar toman el candado de la campaña, así que una pregunta nunca se edita en su sitio con una respuesta debajo. Un envío que trae una pregunta retirada viene de
   la página anterior: se acepta y no se le exigen las preguntas nuevas. Cambiar las preguntas deja vieja la revisión y pide una página nueva.
8. **024-R8** Los **seis pasos en orden**, como en `specs/Done/033`: 1 Página, 2 Revisión, 3 Medición, 4 Dirección o link,
   5 Aprobar, 6 Comprobar. Los pasos 1 a 3 se **calculan** (no se guardan) desde la versión vigente, su revisión y la medición;
   saltarse un paso es 409; si una condición anterior deja de cumplirse, los siguientes se vuelven a bloquear; el servidor decide
   y el navegador solo pinta.
9. **024-R9** Paso 6: tres comprobaciones, cada una con su detalle. (1) **«Se abrió»**: se marca sola (el CRM abrió el link
    (Dueño, 21/12/2026, issue #99: en el enlace del CRM, «Se abrió» lo anota la primera visita con la marca de prueba después de
    aprobar, como en el dominio propio; el botón solo lo confirma y sin esa visita responde 409.)
   del generador, o llegó la etapa «entró» desde el dominio de la página subida). (2) **«Meta recibió Entró con <Pixel>»**: la
   marca una persona con «Ya lo vi en Meta», o sola si la lectura de Meta ya registra la etapa. (3) **«Una inscripción de prueba
   llegó»**: se marca sola con una inscripción hecha desde la página abierta con la **marca de prueba** (opaca, de 24 horas,
   ligada a esa campaña). Con las tres en verde, la landing queda **Publicada**, con quién y cuándo.
10. **024-R10** Inscripción de prueba: el receptor no crea ni toca nada de seguimiento, eventos ni chats; guarda solo que la
    prueba llegó (campaña, hora, dominio y quién la pidió; **sin nombre, teléfono ni correo**); responde como una inscripción
    correcta; y no cuenta en cupos, embudo, atribución ni en la Conversions API. Una marca vencida o ajena se trata como registro
    normal y deja rastro en la auditoría.
11. **024-R11** Publicar una campaña exige lo que el frontend exige (`faltaParaPublicar`): cuenta conectada, nombre, titular, frase y, si la campaña tiene landing, que esté **Publicada**
    (seis pasos) y que su casilla de consentimiento **cubra al menos una finalidad** (`promociones` o `recordatorios`) **por un canal** (`whatsapp` o `email`); la fecha, la sede y los cupos
    se leen del producto y de la fecha del evento (fase 5). Una campaña solo por WhatsApp no necesita landing. No se exige nada del bot (el chatbot lo lleva el dueño aparte). Terminar cierra el registro. Publicar deja el código listo para la landing pública y para el procesador de Lead Ads.
12. **024-R12** Se conservan **dos** páginas por landing, la vigente y la aprobada (`landings.archivo_id` y `archivo_aprobado_id`), para que regenerar no pise la aprobada: la nueva no se sirve
    hasta aprobarla; volver a subir los mismos bytes no cambia nada. Las versiones numeradas no entran (decisión del dueño sobre X1: basta la página en edición y la última aprobada).
**Generador con IA (lo que hoy hace `landing-service`)**
13. **024-R13** Pedir una landing con IA desde la campaña: el servidor arma el brief con lo que ya sabe (evento, sesiones,
    ponentes elegidos, planes, registro, gracias, seguimiento, medios y referencias) y lo valida como hoy (`erroresBrief`): una sesión que
    ya pasó, un cuestionario faltante o una primera variante que no sea la landing bloquean; las secciones sin datos (cifras,
    testimonios, entradas, galería, video, ponentes) **se quitan con un aviso**. El pedido es idempotente y corre en segundo
    plano; cualquiera con permiso sigue su avance por etapas (`validando`, `medios`, `referencias`, `disenando`, `revisando`,
    `exportando`, `listo`, `fallo`) y puede cancelarlo.
14. **024-R14** Datos de marca del kit (hoy `marca/marca.json`), todos en `recursos`: ponentes con sus fotos y si autorizan fotos con IA, cifras y testimonios **solo si están aprobados**
    (`tiene_permiso`), WhatsApp de consultas, redes, dominios propios y la política de privacidad (texto o URL); los Pixels de la marca (`pixel_meta`) y el embudo por defecto es una constante
    del código. **Los ponentes de cada landing se eligen, en orden, como hoy** (al menos uno; sin ninguno, 422 «Elige al menos un ponente», que es lo que hace el proyecto de origen), y lo mismo las fotos y los videos que usa: el brief (`ia_trabajos.entrada`, que se escribe y se lee entero) lleva las listas ordenadas de `recurso_id`. El servidor comprueba, **al pedir la generación y otra vez al armarla**, que cada ponente sea un `recursos` de tipo `ponente`, de esa empresa y esa marca y con permiso vigente (`tiene_permiso` y `permiso_vence_el` no vencido); si uno ya no lo está, la generación se detiene con un motivo claro. El Pixel de la landing se elige entre los de la marca. La IA **nunca inventa** fechas, precios, cifras, testimonios ni nombres: salen del brief o de estos datos; si falta un dato, la sección no sale.
15. **024-R15** El **kit pasa a plantillas** con los mismos 21 componentes y su contrato (`KIT.md`): `Base`, `Seguimiento`
    (Pixel y `window.rn`), `Pie`, `Dato`, `Sesiones`, `Precio`, `BotonPlan`, `Pago`, `BotonRegistro`, `BotonWhatsApp`, `Cifras`,
    `Testimonios`, `Ponente`, `Imagen`, `VideoExterno`, `VideoLigero`, `CuentaRegresiva`, `AgregarCalendario`, `Registro`,
    `CabeceraBase` y `GraciasBase`, más `Privacidad`. La IA solo escribe el tema, la landing, sus secciones, la cabecera del
    cuestionario y la gracias; **nunca** el kit, los datos del evento ni los ajustes del editor.
16. **024-R16** Medios: las fotos se optimizan (lado mayor 2000 px, sin metadatos EXIF o GPS, calidad 82) y los videos se
    bajan a 720 p con un póster; sin `ffmpeg` los videos se omiten con un aviso. Las referencias de la marca (tres siempre) y las
    de los links del brief se capturan en celular (390×844) y escritorio (1440×900); **una** puede ser el **molde** («que se
    parezca a esta»), de la que se guarda una ficha (secciones, escala tipográfica, fuentes, colores, radios, movimiento) sin
    copiar sus textos, logos ni imágenes. Las fuentes del molde se bajan de Google Fonts, nunca de su página. Las fotos con IA son
    **solo del ponente, con su permiso, hasta 3 y aprobadas una por una**.
17. **024-R17** Diseño con IA por rondas con el modelo y la ruta que diga `ia_rutas` (dato, no código): el modelo **solo
    devuelve archivos de la página**; el arnés valida cada ruta contra la lista permitida (`tema.css`, `landing/`, `secciones/`,
    `registro/Cabecera`, `gracias/`), la guarda y corre la revisión («la IA no hace, el sistema ejecuta»). Topes: pasos o
    rondas, tiempo y revisiones por trabajo (hoy 120 pasos y 4 revisiones). Si se corta con trabajo ya escrito, se revisa lo
    hecho y, si pasa, se entrega con aviso. Cupo agotado: el trabajo espera sin gastar y avisa; nunca pasa solo a la clave de pago.
18. **024-R18** Revisión automática antes de dar por buena una página, con los controles de `revisar.ts`. **Bloquean:**
    compila (`build`) y funciona bajo una ruta (`base`); usa el kit (`kit`); fecha, hora, ciudad y lugar vienen de `Dato`
    (`datos`); el botón de registro se ve en la primera pantalla de 390×844 (`cta_visible`); el Pixel manda los eventos de carga
    (`pixel_carga`); sin scroll horizontal a 390 px (`movil_scroll`); peso: landing hasta 1,5 MB, cuestionario y gracias hasta
    500 KB, JS hasta 250 KB (`peso`); solo recursos de Meta, Google Fonts y Google Maps (`dominios`); sin errores de consola
    (`consola`); `alt`, un solo `h1` y `lang="es"` (`accesibilidad`); sin textos de relleno (`relleno`); el formulario corto
    lleva a gracias (`registro_corto`) y el cuestionario completo, con un caso que califica y otro que descalifica
    (`cuestionario_calificado` y `cuestionario_no_calificado`); el evento ya pasado cierra el registro con aviso (`pasado`);
    el registro llega al CRM **una sola vez** y quien no califica no llega (`crm`); y en un evento de pago los botones llevan al
    registro y gracias muestra el pago (`pago`). **Avisan sin bloquear:** imágenes repetidas, fotos de personas recortadas o
    deformadas, texto cortado, casillas desalineadas, scroll horizontal a 1440 px, secciones del brief, contraste (accesibilidad
    tipo axe), `sin_js`, `molde`, `parecido` (distinto del último evento), `ajustes`, `embudo` y `embudo_secciones`.
19. **024-R19** QA visual con IA: un juez con visión mira las capturas de celular y escritorio y devuelve hallazgos
    (imagen recortada, deformada o repetida, texto desbordado, desalineado, contraste, sección vacía, animación rota,
    solapamiento, scroll horizontal); los de gravedad alta o media abren hasta **2 rondas** de arreglos; una ronda que rompe algo
    que bloquea vuelve a lo anterior. **Nunca hace fallar la generación.** El juez es otra ruta que el diseñador.
20. **024-R20** Empaquetado: se exporta con el Pixel real, la URL del receptor único y la base `/l/<código>/v<n>/` (o el dominio
    propio); un zip con `index.html`, `corta/`, `registro/`, `gracias/`, `privacidad/` y sus recursos, con los límites de hoy (30 MB
    el zip, 100 MB descomprimido, 500 archivos, rutas sin `..` ni absolutas, solo tipos de web estática). Se guarda en
    `archivos` junto con las fuentes del diseño (`_fuentes/`, que no se sirven). Cada generación es un `ia_trabajos` y deja su informe (controles, avisos, rondas, tokens) sin costo en dólares con la suscripción.
21. **024-R21** Pedir cambios sobre la landing vigente, retomar una generación cortada y cancelar; los **ajustes del editor
    visual** (CSS de una lista cerrada de propiedades, sin `url()` ni `@import`) se pintan encima del diseño y la IA no puede
    deshacerlos.

**Subida desde afuera (Systeme.io)**
22. **024-R22** Subir una página hecha afuera (HTML de hasta 5 MB o un zip): se guarda sin reserializar, se revisa con los
    detectores de hoy (fechas contra el evento, formulario con nombre y teléfono, campos, día de la campaña) más la IA (solo
    entra lo que cita un fragmento que existe de verdad), y deja **hallazgos** (en `landing_hallazgos`, una de las dos tablas fuera del diseño) bloqueantes o de aviso que una persona puede
    descartar con quién, cuándo y motivo (el del formulario no se descarta). Aprobar exige revisión al día, sin bloqueantes abiertos y con el
    mapeo de la opción del selector a la fecha del evento completo. Se entrega el HTML final (o su fragmento) con el receptor
    único, la medición y el mapeo ya montados.

**Servir la landing**
23. **024-R23** `GET` público sin sesión de `/l/<código>/…` (y del dominio propio con su ruta): sirve la versión aprobada, con
    caché larga para lo inmutable; una campaña en borrador, terminada, de empresa suspendida o inexistente responde el mismo 404.
    Un zip peligroso o un archivo fuera de lista no se sirve.

**Registro único**
24. **024-R24** **Un solo receptor** `POST /l/<código>/registro` con **un solo contrato**, que reemplaza `POST /api/intake` y el `EnvioRegistro` del generador: `registro_id` (UUID), `pagina`, `paso`,
    `completo`, `respuestas` (por id de pregunta), `utm`, `fbclid`, `fbp`, `fbc`, `event_ids` (`lead` y `complete_registration`), `consentimiento_version`, `acepta_privacidad`, `marca_prueba` y `enviado_en`.
    **El mismo `registro_id` llega primero con `completo = false` y después con `completo = true`, y completa el mismo lead.** Es el `id_externo` del lead en la landing (en un formulario de Meta lo es el `leadgen_id`);
    un reintento, un pendiente de `localStorage` o un `keepalive` repetido no duplican, y un parcial repetido o tardío no cambia nada. Responde siempre igual haya o no una persona ya registrada (salvo el 409
    `registro_nuevo` de R26). El teléfono se normaliza como hoy (9 dígitos → `+51`; pregunta 12).
25. **024-R25** **El servidor recalcula** `calificado` y el puntaje con el cuestionario de la campaña y **no confía en el navegador**; si difieren, manda el servidor y se anota la diferencia en
    las trazas. Valida cada respuesta (obligatorias, correo, WhatsApp, opciones que existen, palabra exacta sin tildes ni mayúsculas; en un parcial, las del paso enviado). **El consentimiento sale del servidor**: la versión que
    manda la página debe ser la de la landing (si no, 422), y el texto y lo que cubre se leen de `landings.consentimiento`; la IP sale de la conexión, nunca del cuerpo. **Sin la casilla marcada no se manda ni
    se guarda nada** (R38). Quien se había dado de baja y vuelve a marcar la casilla queda **aceptado otra vez** (lo registra seguimiento).
26. **024-R26** Con un registro, parcial o completo, el receptor llama a `RegistrarDesdeLanding` (con `completo`, `id_externo = registro_id`, la marca y el producto de la campaña y el origen con UTM, `fbclid`,
    `fbp` y `fbc`) y mapea sus errores (`SinConsentimiento`, `DatoInvalido { campo }`, `EmpresaNoDisponible`, `IdExternoDeOtroRegistro` y `Almacen`) a respuestas sin revelar datos. **Quien deja sus datos y no termina se guarda ya como lead normal** (`completo =
    false`). **La inscripción, la Conversions API y la confirmación por WhatsApp (`EncolarPlantilla`, pregunta 13) salen solo al completarse y una sola vez**, si el registro calificó y no es de prueba; **con un envío completo el
    receptor los intenta siempre** (también con `SinCambios`) y cada uno es idempotente por el lead (inscripción por lead y fecha; `eventos_salida` por su único; `EncolarPlantilla` con la clave `confirmacion:{lead_id}`).
    Si el **teléfono se corrige entre el primer y el último paso**, seguimiento responde `IdExternoDeOtroRegistro` sin guardar: el JS genera un `registro_id` nuevo cuando cambia el teléfono y, de respaldo, el receptor
    responde 409 `registro_nuevo` para que la página genere otro y reenvíe **una sola vez**; el lead incompleto del teléfono viejo se queda. **La oportunidad nace sin asesor.** La **firma real** de `RegistrarDesdeLanding` (rama `feature/registro-landing`, commit `bb19809`, todavía en revisión) está en «Reparto»: `completo`, `ResultadoRegistro` con `quedo_completo()` y `ErrorRegistro`. **Nuestro receptor mantiene R39 y no usa `quedo_completo()` para decidir los tres efectos:** con un envío completo los intenta siempre, también con `SinCambios`, porque son idempotentes por lead y así se recupera una caída entre `Completado` y la inscripción (con `quedo_completo()` ese reintento ya no avisaría nunca). El receptor valida `campana_id` y `producto_id` antes de llamar.
27. **024-R27** Tope de pedidos en lo público (pregunta 11): tamaño máximo del cuerpo, pedidos a la vez, campo trampa
    (`sitio_web`) y pedidos por campaña y por minuto: **60 personas por minuto por campaña**; como el parcial y el completo cuentan cada uno, el tope configurado es de **120 pedidos por minuto** por campaña. Nada de esto bloquea a una persona real que se registra una vez.

**Medición y atribución**
28. **024-R28** Medición de cada landing: el Pixel de su cuenta, el prefijo de eventos y las etapas del embudo (cada una con su disparador: `entro`, `seccion:<id>`, `bajo:25|50|75|100`,
    `clic:registro|whatsapp|pago`, `formulario`, `paso:<n>`, `registro`, `califico`; el nombre va al Pixel como `Etapa_<prefijo>_<Nombre>` y no pasa de 50 caracteres). Las etapas van al Pixel de Meta; el
    recorrido propio no se cuenta (decisión del dueño sobre X4: basta el Pixel de Meta) y no hay `POST /l/<código>/etapas`. Para una página subida, `medicion.js` lleva esa configuración (nunca el token de Meta).
29. **024-R29** **Lectura de Meta del Pixel, con su historial** (simulada en local; dueño, 2026-12-17): cada 30 minutos (configurable; se apaga) un trabajo lee de Meta cuántas veces llegó cada etapa a cada Pixel, **por hora**, y lo
    guarda en **`pixel_conteos`** (solo `Etapa_*`, `PageView` y `Lead`; una hora releída con otro conteo se actualiza). La primera lectura llega hasta **7 días** atrás (el tope de Meta) y las siguientes empiezan en la
    **última hora leída menos 3 horas**. «Actualizar ahora» lee los Pixels de una campaña y **no relee uno leído hace menos de 60 s**. **Dos lecturas a la vez del mismo Pixel, con varios servicios levantados, no ocurren:**
    la lectura toma un cerrojo en el propio Pixel (`recursos.leyendo_hasta`, 5 minutos, vence solo) y la que no lo logra se descarta. Alimenta la comprobación 2, que se marca sola. No guarda datos de personas.
30. **024-R30** Atribución: **no hay tabla propia**; la campaña de cada persona es `leads.campana_id` (con `origen` y los datos de UTM, `fbclid`, `fbp` y `fbc` en `datos_originales`) y un contacto
    cuenta **una sola vez** por campaña aunque haya llegado por dos canales. El embudo de la campaña cuenta registros, inscritos, confirmados y asistentes (lectura por lotes a seguimiento y a eventos)
    y los clics a WhatsApp que registra chats como `leads`.
**Meta, simulado**
31. **024-R31** Receptor de webhooks de Meta: el `GET` de verificación devuelve `hub.challenge` solo con `hub.verify_token`
    correcto; el `POST` exige `X-Hub-Signature-256` válido sobre el cuerpo exacto (HMAC-SHA-256 con `hmac`, `sha2` y `hex`,
    en tiempo constante); sin firma o con firma mala, 401 y nada se guarda. Cada aviso se guarda una sola vez por
    `(proveedor, id_externo)`, se responde 200 sin esperar y un trabajador supervisado lo procesa con reintentos y tope. Es
    común: Chats registra el suyo para los mensajes.
32. **024-R32** Lead Ads: con el `leadgen_id` el procesador pide los datos de la persona a la Graph API (simulada en local con el token de la integración) y los entrega a seguimiento con `via = FormularioMeta`, `id_externo = leadgen_id` y la campaña que
    corresponda al formulario; sin campaña, se retiene el aviso hasta 90 días sin crear lead y se reprocesa al vincular una campaña con consentimiento (dueño, 2026-12-18). **El consentimiento lo declara la campaña** (dueño, 2026-12-17): al crear una campaña con formulario de Meta, el equipo copia el texto que puso en Meta
    y marca qué cubre, en su fila de `landings` (sin página); **sin eso la campaña no recibe leads de Meta**. Un aviso que llega de una campaña que todavía no lo declaró **no se pierde en silencio**: queda con su motivo visible
    (`sin_consentimiento_declarado`) y **se reprocesa cuando se declare**, dentro de la retención de 90 días.
33. **024-R33** Conversions API (simulada): al **completarse** un registro calificado (y no ser de prueba), el receptor escribe en `eventos_salida` `Lead` y `CompleteRegistration` con **los mismos `event_ids` que usó el
    Pixel del navegador**, con los datos de contacto en hash SHA-256; un trabajador los envía con reintentos y tope, sin duplicar. Un parcial no escribe nada. El consentimiento ya está garantizado: sin casilla no hay registro. El
    contenido personal se quita cuando se envía.
34. **024-R34** Todo se prueba en local con **Meta simulado** (Graph API, Lead Ads y Conversions API falsas, avisos firmados
    con un App Secret de prueba) y **un modelo falso** (sin gastar cupo): ninguna prueba toca cuentas, tokens, números ni la
    suscripción real de ChatGPT.

**Calidad**
35. **024-R35** Entradas hostiles (comillas, `%`, `_`, caracteres de control, textos larguísimos, JSON o zip mal formados o
    enormes, firma mal formada, rutas con `..`) se rechazan o se tratan como texto; nada llega al SQL sin parametrizar. Las URL de
    referencia que da una persona no pueden apuntar a la red interna (no hay SSRF). No se registran teléfonos, nombres, tokens ni
    el App Secret.
36. **024-R36** Cada ruta nueva tiene su tope de viajes a PostgreSQL en `apps/api/tests/sentencias.rs` y entra al contrato
    OpenAPI (`docs/api/openapi.json`, con su prueba de contrato).
37. **024-R37** **Solo las tablas del diseño** (regla del dueño, 2026-12-16): `docs/bd/modelo.txt` y `bd.sql` mandan; todo dato nuevo vive en una tabla y columna del diseño, se calcula o sale de otra
    fase. La 024 crea **14 tablas: 9 del diseño** (`integraciones`, `cuentas_anuncios`, `recursos`, `campanas`, `landings`, `landing_pasos`, `formulario_preguntas`, `webhooks_recibidos`, `eventos_salida`),
    **2 fuera del diseño aprobadas por el dueño** (`landing_hallazgos`, 2026-12-16; `pixel_conteos`, 2026-12-17) y **3 de auditoría**. **El Pixel vive en un solo lugar: `recursos` tipo `pixel_meta`**; la cuenta, la landing y
    `pixel_conteos` apuntan ahí con clave foránea. Cada columna nueva en una tabla del diseño tiene su porqué (`plan.md` §4.3), cada relación con otra tabla es una clave foránea real y quien actúa apunta a
    `usuarios.usuarios (id)`. Una prueba compara las migraciones con esa lista. (20/12/2026: `integraciones` pasó a ser solo la del módulo de la spec 023, `integraciones.integraciones`; la 024 la usa por `integraciones-api` y crea 13 tablas, 8 del diseño.)
38. **024-R38** **La casilla de consentimiento va en el primer paso** (cambio en el kit y su JS, pregunta 30): con los datos de contacto, desmarcada por defecto, con el texto y la versión de la landing; sin ella el
    motor no deja avanzar y **no manda ni guarda nada**. Al terminar el paso 1 manda `completo = false` y al terminar todo `completo = true` con el **mismo `registro_id`**; si cambia el teléfono genera uno nuevo; ante el 409
    `registro_nuevo` genera otro y reenvía una sola vez. El Pixel manda `Lead` y `CompleteRegistration` solo al completar. En el formulario corto (un paso) la casilla va en ese paso. La revisión suma el control que bloquea
    `casilla_paso_1`.
39. **024-R39** **Recuperación sin reintento:** un envío completo deja una fila `registro_completo` en `eventos_salida` (`entidad_id = registro_id`, con lo necesario para repetir los pasos) antes de llamar a seguimiento;
    si el pedido se cae a medias y la persona no vuelve, un trabajador supervisado repite los pasos (idempotentes) con espera creciente y tope; al terminar se borran los datos personales de la fila. Sin tabla nueva.
40. **024-R40** **Se respeta el diseño visual que ya existe** (regla del dueño, 2026-12-17): no se aplica otro. El kit de 21 componentes, sus estilos (`marca.css`, `tema.css` y los de cada componente) y las pantallas del proyecto de
    origen se **portan tal como se ven hoy**, y una prueba compara la página portada con la original (capturas a 390 y 1440 px, con un umbral de diferencia configurable). **Todo cambio visible se le muestra al dueño antes de darlo por
    hecho.** Los cambios visibles ya conocidos, que pasan por esa aprobación antes de su tarea: (1) la **casilla de consentimiento en el primer paso** (R38, y su texto, que ahora viene de la landing); (2) **una sola entrada por
    landing** (X3). Ambos se decidieron antes de esta regla y se muestran de todos modos. **Elegir los ponentes de cada landing no cambia:** se conserva.

## Escenarios de aceptación (cada uno lleva `// Aceptación: 024-A#` en su prueba)

El arnés compara las pruebas con los escenarios de B1 según el orden del plan §16. Los requisitos R1 a R40 mantienen su
numeración. Los escenarios de los bloques siguientes conservan la viñeta hasta abrir su bloque. La lectura simulada
del Pixel corresponde a B3 y en B1 se comprueba el aislamiento de sus conteos (A74). La validación del zip se hace
cuando se incorpore el empaquetado de B2. La cobertura de cada bloque exige también pasar la verificación completa y el E2E.

**Campañas y pasos**
1. **[024-A1]** Con `campanas:manejar`, crear una campaña con producto, cuenta y frase: queda en `borrador` con un `codigo` único de 8 caracteres; con `version` vieja, editar da 409.
2. **[024-A2]** Los datos de una campaña publicada no se editan (409 `campana_publicada`); su cuestionario sí, con la regla de R7.
3. **[024-A3]** Sin la landing publicada, publicar una campaña con landing da 409 `falta_para_publicar` con el motivo.
4. **[024-A4]** Los pasos 1 a 3 se calculan: subir otra versión vuelve a bloquear los pasos 4 a 6; completar el paso 5 antes del 4 da 409.
5. **[024-A5]** Las tres comprobaciones del paso 6 en verde dejan la landing Publicada con quién y cuándo; con dos, sigue «Aprobada · falta comprobar».
6. **[024-A6]** Un registro con marca de prueba vigente no llega a seguimiento ni a eventos; guarda solo que llegó, sin nombre, teléfono ni correo; marca la comprobación 3.
7. **[024-A7]** Una marca de prueba vencida o de otra campaña se trata como registro normal y deja su rastro en la auditoría.
8. **[024-A8]** Con `campanas:ver` pero sin `campanas:manejar`, crear da 403; la campaña de otra empresa da 404.

**Generador**
- **A9** Pedir una landing con una sesión que ya pasó da 422 con el motivo; con cifras sin aprobar, la sección `cifras` se quita con aviso.
- **A10** Un pedido repetido con la misma clave no crea otra generación.
- **A11** Con el modelo falso, una generación termina `listo`: zip guardado en `archivos`, controles, informe y una versión nueva sin aprobar.
- **A12** Si el modelo escribe fuera de las rutas permitidas (kit, datos del evento, ajustes), el arnés lo rechaza y lo deja en el informe; los datos no cambian.
- **A13** Un control que bloquea (por ejemplo, un `h1` repetido o un recurso de otro dominio) impide entregar y la generación termina `fallo` con el motivo en palabras simples.
- **A14** Si el modelo falso devuelve sin saldo después de escribir algo que pasa la revisión, se entrega con aviso; si no pasa, falla con la causa `sin_saldo`.
- **A15** Sin cupo del plan, la generación queda en espera y avisa; no usa otra conexión de pago.
- **A16** El QA visual con hallazgos altos abre una ronda de arreglos y vuelve a revisar; con la ruta de juez sin conexión, se salta con aviso y la generación no falla.
- **A17** Una foto con IA de un ponente sin permiso no se crea; con permiso, queda como borrador y no entra a la página hasta que una persona la apruebe.
- **A18** Regenerar con una versión aprobada no cambia lo que sirve `/l/<código>/` hasta aprobar la nueva.
- **A19** Un zip con `..`, un archivo de más de 30 MB, más de 500 archivos o un tipo no permitido se rechaza.

**Subida y revisión**
- **A20** Subir un HTML con la fecha del día equivocado crea un hallazgo bloqueante; sin nombre o teléfono, uno que no se puede descartar; la IA que cita un texto inexistente no crea hallazgo.
- **A21** Aprobar con bloqueantes abiertos, revisión vieja o mapeo incompleto da 409 con los motivos.

**Servir**
22. **[024-A22]** `GET /l/<código>/` de una campaña publicada devuelve la versión aprobada; en borrador, terminada, suspendida o inexistente, el mismo 404.

**Registro único**
23. **[024-A23]** Un envío completo califica en el servidor aunque el navegador diga lo contrario (y al revés); queda anotada la diferencia.
24. **[024-A24]** Un envío completo llama a seguimiento una vez; el mismo `registro_id` repetido a la vez no duplica lead ni oportunidad.
25. **[024-A25]** Un **parcial solo** (`completo = false`, con la casilla marcada) crea un lead incompleto: no hay inscripción, ni filas de la Conversions API, ni confirmación por WhatsApp.
26. **[024-A26]** El consentimiento viene del servidor: una versión que no es la de la landing da 422; el texto y lo que cubre salen de `landings.consentimiento`; quien se había dado de baja y vuelve a marcar queda aceptado otra vez.
27. **[024-A27]** Los errores de seguimiento (`SinConsentimiento`, `DatoInvalido`, `EmpresaNoDisponible`, `Almacen`) se traducen sin revelar si la persona existe: la respuesta es la misma. Quien se había dado de baja y vuelve a registrarse queda aceptado otra vez (no hay error `Suprimido`).
28. **[024-A28]** Un campo trampa lleno responde 202 sin crear nada; un cuerpo de más de 16 KB da 413; pasado el tope por minuto, 429 con `Retry-After`.
29. **[024-A29]** Con los datos de eventos, un registro completo con fecha crea la inscripción después del lead; un fallo de eventos no pierde el lead y el reintento lo completa.
30. **[024-A30]** Con el lead nuevo y calificado se encola una sola confirmación por WhatsApp.

**Medición y atribución**
31. **[024-A31]** No existe `POST /l/<código>/etapas` (basta el Pixel de Meta): pedirla da 404; la landing manda sus etapas solo al Pixel.
32. **[024-A32]** La lectura periódica y «Actualizar ahora» guardan en `pixel_conteos` los conteos por hora de `Etapa_*`, `PageView` y `Lead`; una hora releída con otro conteo se actualiza; con «Entró» después de aprobar, la comprobación 2 se marca sola.
33. **[024-A33]** Un contacto que llegó a una campaña por dos canales (`leads` con dos `origen`) cuenta una vez en el total; la campaña se lee de `leads.campana_id`.

**Meta simulado**
34. **[024-A34]** El `GET` de verificación devuelve el reto solo con el token correcto.
35. **[024-A35]** Un aviso sin firma, con firma ajena o con un byte cambiado da 401 y no se guarda.
36. **[024-A36]** El mismo aviso cinco veces a la vez se guarda una sola vez.
37. **[024-A37]** Un `leadgen` con campaña ligada entra a seguimiento con origen `formulario_meta`; sin campaña, el aviso se conserva hasta 90 días y se reprocesa al vincular una campaña con consentimiento.
38. **[024-A38]** La Conversions API falsa recibe `Lead` y `CompleteRegistration` desde `eventos_salida` con los mismos `event_ids` del registro, con teléfono y correo en hash, una sola vez aunque se reintente (`UNIQUE (empresa_id, tipo, entidad_id)`); un registro de prueba o sin consentimiento no escribe nada; al enviarse se quita el contenido personal.
39. **[024-A39]** Una empresa suspendida no admite cambios: el aviso queda con error `empresa_suspendida`.

**Seguridad y estructura**
40. **[024-A40]** Sin la seguridad por fila, una empresa vería lo de otra (se rompe a propósito y se comprueba que falla); `crm_app` no puede borrar ni es dueño de las tablas.
- **A41** Una URL de referencia a `127.0.0.1` o a la red interna se rechaza.
42. **[024-A42]** Los permisos nuevos están en el catálogo y los roles base nacen con ellos; una prueba compara el enum con `usuarios.permisos`.
43. **[024-A43-B1]** En B1 se comprueban los cuatro módulos ya incorporados y la independencia de seguimiento. El quinto corresponde al generador.
- **A43** Las pruebas de arquitectura prueban que los cinco módulos no forman ciclos y que `seguimiento` no depende de `captacion`.
44. **[024-A44]** Publicar una campaña cuya casilla de consentimiento no cubre ninguna finalidad y canal da 409 `falta_para_publicar`; con `promociones` por `whatsapp`, se publica.
45. **[024-A45-B1]** En B1 se comprueban las 13 tablas de anuncios, campañas y webhooks con sus claves. La tabla de auditoría de generador sigue pendiente.
- **A45** Las migraciones de la 024 crean exactamente las 14 tablas de R37 (9 del diseño, `landing_hallazgos`, `pixel_conteos` y 3 de auditoría; una prueba las compara); ninguna otra, y cada relación con otra tabla tiene su clave foránea.
46. **[024-A46]** Una campaña con landing publicada tiene la vigente y la aprobada: regenerar no cambia lo que sirve `/l/<código>/` hasta aprobar; con la misma huella no hay cambio.
47. **[024-A47]** En `borrador`, editar una pregunta la cambia en su sitio; desde que la campaña se publicó por primera vez, editarla la **retira** (`retirada_en`) y crea otra fila, **siempre**, aunque no tenga respuestas; las respuestas guardadas conservan su pregunta y su sentido.
48. **[024-A48]** Una pregunta retirada no sale en la página nueva ni se exige; su `orden` queda libre para la fila nueva.
49. **[024-A49]** Un envío que trae una pregunta retirada (página anterior) se acepta, se valida y se califica con la definición de esa pregunta, y no se le exigen las preguntas nuevas; un envío sin ninguna retirada se valida contra las activas.
50. **[024-A50]** Cambiar las preguntas deja vieja la revisión (`revision_huella`) y bloquea los pasos siguientes hasta tener una página nueva aprobada; mientras tanto se sigue sirviendo la aprobada.
51. **[024-A51]** Descartar un hallazgo sin motivo, o sin quién y cuándo, lo rechaza la base (`CHECK`); el hallazgo del formulario no se descarta; el descarte lo hace una persona con `campanas:manejar` y queda en la auditoría.
52. **[024-A52]** La política de lectura pública por código en `campanas`: sin código fijado no se ve nada; con el código de otra campaña no se ve esta; una campaña no publicada no se ve; nunca se listan varias (cuatro pruebas, demostradas fallando). El puerto devuelve solo ids.
53. **[024-A53]** Con WhatsApp sin conectar, la confirmación queda **en cola** (`EncolarPlantilla`) una sola vez y no sale; la 024 no usa `/v1/bot`, `client_id`, el estado «bot» ni calificaciones.
54. **[024-A54]** **Parcial y luego completo:** el mismo `registro_id` completa el mismo lead (resultado `Completado`); salen una sola inscripción, una sola pareja de filas de la Conversions API y una sola confirmación.
55. **[024-A55]** **Completo directo** (sin parcial): crea el lead completo y salen los tres efectos una sola vez.
56. **[024-A56]** **Completo dos veces** (reintento): el segundo da `SinCambios` y no duplica el lead, la inscripción, las filas de `eventos_salida` ni la confirmación (clave `confirmacion:{lead_id}`).
57. **[024-A57]** **Parcial tardío o repetido** (después del completo, o dos veces): da `SinCambios` y no cambia nada; no dispara ningún efecto.
58. **[024-A58]** **Sin casilla:** la página no manda nada; si un envío llegara sin `acepta_privacidad`, el receptor responde 422 y no guarda nada (ni lead ni fila de recuperación).
59. **[024-A59]** **Teléfono corregido** entre el primer y el último paso: el JS usa un `registro_id` nuevo; si llegara el viejo, seguimiento responde `IdExternoDeOtroRegistro`, el receptor 409 `registro_nuevo` sin guardar, y la página reenvía una sola vez; el lead incompleto del teléfono viejo se queda.
60. **[024-A60]** **Caída entre `Completado` y la inscripción, con reintento:** el reintento recibe `SinCambios`, pero el receptor intenta de todos modos los tres efectos y quedan una inscripción, una pareja de filas y una confirmación.
61. **[024-A61]** **Caída sin reintento:** la fila `registro_completo` de `eventos_salida` queda sin `enviado_en`; el trabajador repite los pasos y completa lo que falta, una sola vez; terminado, el `contenido` ya no trae datos personales.
62. **[024-A62]** **Carrera entre publicar y editar:** con dos pedidos a la vez, o la edición ocurre en `borrador` (en su sitio) antes de publicar, o ocurre ya publicada (retira y crea); nunca queda una pregunta editada en su sitio con una respuesta debajo.
63. **[024-A63]** Un aviso de Meta con firma ausente o mala no llama a `empresa_del_canal`; con firma válida, el puerto devuelve solo `(EmpresaId, CanalId)`.
- **A64** El control `casilla_paso_1` de la revisión bloquea una página cuya casilla no esté en el primer paso, junto al contacto, o que envíe sin ella.
- **A65** **Paridad visual:** la página de ejemplo portada (`sitio/src/eventos/ejemplo` de renaser-crm) y su original, capturadas a 390 y 1440 px, difieren menos que el umbral configurado; las únicas diferencias admitidas son las **aprobadas por el dueño** (casilla en el primer paso y una sola entrada), y sin ellas la prueba falla.
- **A66** Un cambio visible que el dueño no aprobó (otro color, fuente, espaciado o componente) hace fallar la prueba de paridad; cada cambio visible queda anotado en la tarea con la fecha de su aprobación.
- **A67** Pedir la generación con una lista ordenada de ponentes guarda esa lista en el brief; el primero es el ponente por defecto del kit (`Ponente` sin id) y las fotos y videos del brief son los elegidos.
- **A68** Pedir la generación **sin ningún ponente** da 422 «Elige al menos un ponente».
- **A69** Un ponente que ya no es de tipo `ponente`, es de otra empresa o marca, o tiene el permiso vencido (`permiso_vence_el` pasado o `tiene_permiso` falso) detiene la generación, **al pedirla y otra vez al armarla**, con un motivo claro.
70. **[024-A70]** Una landing con un Pixel que no es un `recurso` de tipo `pixel_meta` de su empresa y marca da 422; una cuenta o landing sin Pixel propio usa el de su cuenta.
71. **[024-A71]** La **primera lectura** de un Pixel empieza 7 días atrás y las siguientes en la última hora leída menos 3 horas, sin pasar nunca de los 7 días.
72. **[024-A72]** **Dos servicios a la vez** no leen el mismo Pixel: el segundo no obtiene el cerrojo y descarta su lectura; si el primero se cae, el cerrojo vence a los 5 minutos y otro lo toma.
73. **[024-A73]** «Actualizar ahora» no relee un Pixel leído hace menos de 60 segundos; la lectura periódica salta uno leído hace menos de 15 minutos por otro servicio.
74. **[024-A74]** `pixel_conteos` es único por `(empresa, Pixel, evento, hora)`, tiene clave foránea al recurso y seguridad por fila (una empresa no ve los conteos de otra, demostrado fallando) y **no guarda datos de personas**.
75. **[024-A75]** Si Meta falla, la lectura no deja conteos nuevos, libera el cerrojo y deja el motivo resumido en la auditoría de `anuncios` **solo cuando el resultado cambia**, sin token ni respuesta de Meta.
76. **[024-A76]** El receptor toma la campaña, el producto y la marca **de la campaña publicada que ubicó por su código**, nunca del cuerpo; un `campana_id` o `producto_id` de otra empresa o marca no llega a seguimiento (y cuando existan las claves foráneas, tampoco entra a la base).
77. **[024-A77]** La cobertura del consentimiento que el receptor manda sale de `landings.consentimiento` con los tipos de `kernel` (finalidad y canal), con versión de 1 a 40 y texto de 1 a 2 000 caracteres y al menos una cobertura; una landing con otra cosa no se publica.
78. **[024-A78]** Con un envío completo que devuelve `SinCambios` (el lead ya estaba completo), el receptor igual intenta inscripción, filas de `eventos_salida` y confirmación, y no se duplica ninguna.
79. **[024-A79]** Un aviso `leadgen` de una campaña **sin consentimiento declarado** no crea lead: queda en `webhooks_recibidos` con `error = 'sin_consentimiento_declarado'`, sin reintentos, y aparece en la lista de avisos con error de la empresa.
80. **[024-A80]** Al declarar el consentimiento de esa campaña, los avisos con ese error se **reprocesan** (`intentos` en cero) y crean su lead una sola vez (idempotente por `leadgen_id`); los que siguen sin campaña declarada vuelven a quedar con el mismo error.
81. **[024-A81]** Un aviso con error que pasa de los **90 días** se purga; antes de eso no se pierde.
82. **[024-A82]** La lista de avisos con error muestra solo los de la empresa de quien la pide (id, fecha, motivo e intentos; nunca el contenido), demostrado fallando con otra empresa.
83. **[024-A83]** Una campaña con formulario de Meta y su fila `landings` sin página (sin archivo) no se sirve en `/l/<código>/` (404) y no exige los seis pasos de página.
84. **[024-A84]** Un registro de una marca **archivada** se acepta y el lead se guarda; una marca inexistente o de otra empresa da `DatoInvalido` y no se guarda nada.
85. **[024-A85]** Quien ya tenía una oportunidad abierta de esa marca y vuelve a registrarse: seguimiento deja una nota en su historial y el receptor no crea ni duplica nada por su cuenta (una sola oportunidad, una sola nota).

## Criterios de éxito («terminado» se acuerda aquí, antes del código)
1. `scripts/verificar.sh` en 0 (dominio, casos de uso con dobles, integración con PostgreSQL 18 con RLS rota a propósito,
   HTTP por ruta, aceptación A1 a A43, seguridad, y `cargo audit` y `cargo deny` con los crates que el dueño apruebe).
2. `scripts/e2e.sh` en 0 con una sección «Landing de punta a punta»: **generar con el modelo falso, revisar, recorrer los seis pasos
   (con la marca de prueba), publicar la campaña, registrarse por la landing y ver el lead en seguimiento con su campaña**; más un
   aviso `leadgen` firmado y una Conversions API falsa. Sin red externa ni secretos reales.
3. Cada control de la revisión de §R18 tiene una prueba que lo hace fallar a propósito y otra que lo pasa.
4. `revisor` (otro modelo que el implementador) y `verificador` independiente en «ok».
5. **Prueba con la suscripción real de ChatGPT:** solo después de aprobar el PR, en local, una landing, sin publicar; la autoriza
   el dueño aparte (regla del proyecto: nada solo-real sin preguntar).

## Preguntas que se le hicieron al dueño (todas contestadas: ver «Aclarado»)
Cada una con opciones y la recomendada primero. Se conservan para que se vea qué se eligió y qué se descartó. Antes eran bloqueantes: 1 a 5, 8, 11, 12 y 20. El resto podía decidirse al aprobar
el plan. Los crates se piden como pide `no-inventar.md`: qué resuelven, por qué no alcanza lo aprobado, quién los mantiene,
versión estable (con `cargo info`), licencia y enlace. **Ninguno está elegido: ninguna pieza entra al `Cargo.toml` sin tu visto
bueno.** Ninguno de los crates de abajo está hoy en `Cargo.lock`.

**A. Herramientas del generador (crates y servicios)**
1. **Motor de plantillas para el kit (los 21 componentes y las páginas de la IA).** El stack aprobado no trae uno.
   - **(a) Recomendada: `minijinja` 3.1.0** (Apache-2.0, https://docs.rs/minijinja/3.1.0, repositorio de Armin Ronacher,
     autor de Flask y Jinja2). Cada componente es una macro; la IA escribe plantillas que solo pueden llamar a esas macros y se
     validan antes de guardarlas; las plantillas se pueden cargar de texto en memoria, sin tocar el disco.
   - (b) `askama` 0.16.1 (MIT o Apache-2.0, https://docs.rs/askama/0.16.1, comunidad askama-rs): plantillas **compiladas** con el
     programa; la IA no puede escribir plantillas nuevas, así que no sirve para el diseño libre.
   - (c) `tera` 1.20.1 (MIT, https://docs.rs/tera/1.20.1, Vincent Prouillet; hay una 2.4.0 más nueva): parecida a (a), con más
     dependencias.
2. **Leer y reescribir HTML** (revisión de la página subida, montaje sin reserializar, comprobar el `h1`, los `alt` y los
   `data-seccion`). Hoy es `jsoup`.
   - **(a) Recomendada: `scraper` 0.29.0 + `lol_html` 3.0.3.** `scraper` (ISC, https://docs.rs/scraper/0.29.0, org. rust-scraper)
     para leer con selectores; `lol_html` (BSD-3-Clause, https://docs.rs/lol-html, Cloudflare) para insertar atributos sin tocar el
     resto del documento byte a byte (el HTML final tiene que ser reproducible, como hoy).
   - (b) Solo `scraper`: no sabe reescribir sin reserializar; el montaje de una página subida cambiaría su HTML.
   - (c) Solo `lol_html`: leer la estructura es incómodo y los detectores se vuelven frágiles.
3. **Navegador sin pantalla para revisar, capturar y comparar** (hoy Playwright 1.63 con Chromium). **¿Sirve el `render` que ya se
   conserva?** Tal como está, **no**: solo expone `GET /health`, `POST /render`, `POST /cards` y `POST /reel` (láminas de
   carrusel y flyer en PNG); no abre una página cualquiera, no mide ni ejecuta un guion.
   - **(a) Recomendada: ampliar `render`** con dos endpoints (`POST /pagina/capturar`: abrir una página por URL con celular o
     escritorio, bajar de a poco y devolver capturas; y `POST /pagina/sondear`: ejecutar el guion de la revisión y devolver las
     medidas). Reutiliza el Chromium y Playwright que ya tiene, y la lógica de `revisar.ts` y `visual.ts` pasa casi igual (menos
     riesgo de regresión «tal como hoy»); en Rust queda la decisión de cada control, las rondas y el informe. Es la misma mejora
     que la spec 012 dejó para después (§28) y se escribe como **spec aparte de `render`**; el generador la llama por HTTP con
     `plataforma::cliente_http`, con tiempo máximo y tope a la vez.
   - (b) `chromiumoxide` 0.9.1 (MIT o Apache-2.0, https://docs.rs/chromiumoxide/0.9.1, mantenedor mattsse): el navegador se
     maneja desde Rust por el protocolo CDP; hace falta Chromium en la máquina del servicio y más código propio.
   - (c) `headless_chrome` 1.0.22 (MIT, https://docs.rs/headless_chrome/1.0.22, org. rust-headless-chrome): igual que (b) pero
     síncrono (se corre en hilos aparte).
4. **Accesibilidad tipo axe** (contraste, hoy `axe-core` 4.14.1, licencia MPL-2.0, de Deque, es un archivo de JavaScript que se
   inyecta en el navegador).
   - **(a) Recomendada:** dependencia de `render` si la pregunta 3 es (a); si es (b) o (c), se copia `axe.min.js` al repositorio
     y se inyecta. Solo **avisa**, no bloquea (como hoy).
   - (b) Comprobaciones propias de contraste con los colores calculados que devuelve el navegador: menos reglas que axe.
5. **Procesar imágenes y videos, y comprimir.** Hoy `sharp` y `ffmpeg`. Una landing llega a un zip de hasta 30 MB.
   - **(a) Recomendada: `image` 0.25.10** (MIT o Apache-2.0, https://docs.rs/image/0.25.10, org. image-rs) para ajustar tamaño,
     recortar, medir los bordes con transparencia y armar la hoja de contactos (sale PNG o JPEG, que `archivos` ya acepta);
     **`ffmpeg` del sistema** (sin crate, con `std::process::Command`) para los videos y el WebP.
   - (b) Solo `ffmpeg` del sistema para todo (sin crates): se pierden el recorte por atención y los bordes con transparencia (los
     usa el molde).
   - (c) `image` + `fast_image_resize` 6.2.0 (MIT o Apache-2.0, https://docs.rs/fast_image_resize/6.2.0): más rápido, sin
     necesidad hoy.
   - **El zip** (leer, validar y escribir) **no lo trae la biblioteca estándar:** hace falta **`zip` 9.9.0** (MIT,
     https://docs.rs/zip/9.9.0, org. zip-rs; también lo pide la decisión 4). Alternativa (que contradice «empaquetadas»): guardar
     cada archivo suelto en `archivos`. **Recomendada: `zip`.**
6. **El JavaScript que corre en el navegador de la persona** (el motor del cuestionario, el Pixel, las etapas, la cuenta
   regresiva, el `.ics`: unas 600 líneas que hoy son TypeScript) no puede ser Rust.
   - **(a) Recomendada:** pasarlo a archivos `.js` planos del repositorio, mantenidos a mano, sin Node en el servicio; el servidor
     es la fuente de verdad de `calificar` y el del navegador solo orienta; los prueba la propia revisión en el navegador.
   - (b) Reescribirlo como WebAssembly: pide crates de puente y no aporta, porque la decisión sensible ya la toma el servidor.
7. **La skill de diseño `impeccable`** (Apache-2.0; 11 KB de `SKILL.md` más `reference/`, en
   `landing-service/.claude/skills/impeccable`): la usa Codex como herramienta, con scripts de Node.
   - **(a) Recomendada:** pasar su texto (`SKILL.md` y las referencias de diseño) como parte del prompt del diseñador, **sin los
     scripts**.
   - (b) No migrarla: el prompt de 250 líneas ya trae las reglas de diseño.

**B. Diseño y reglas**
8. **Versiones de la página al regenerar** (decisión 2: solo si hacen falta).
   - **(a) Recomendada:** versiones numeradas e inmutables (`v1`, `v2`…) de la **misma** landing, como hoy: la aprobada sigue
     sirviéndose hasta aprobar la nueva; sin variantes.
   - (b) Solo dos copias: la vigente y la aprobada.
   - (c) Sin versiones: regenerar pisa la página aprobada.
9. **Entrega por bloques dentro de esta spec** (el generador completo es muy grande).
   - **(a) Recomendada:** B1 campañas, pasos, receptor único y servir; B2 generador núcleo (marca, kit, medios, diseño,
     revisión, empaquetado); B3 Meta simulado (webhooks, Lead Ads, Conversions API); B4 QA visual, molde y fotos al estilo del
     molde; B5 subida de Systeme.io. Cada bloque se aprueba y se prueba solo; lo visible se muestra al dueño antes (R40).
   - (b) Todo junto en una sola entrega.
   - (c) Sacar el molde y la subida de Systeme.io a otra spec.
10. **Conversions API: ¿qué se envía y con qué permiso?**
    - **(a) Recomendada:** solo `Lead` y `CompleteRegistration` de un registro **completo, calificado, no de prueba y con la casilla de
      privacidad aceptada**; con teléfono y correo en hash; mismos `event_ids` que el Pixel.
    - (b) También los que no califican (otro evento): cambia lo que Meta aprende; hoy el Pixel no lo hace.
11. **Tope de pedidos en lo público** (cuerpo, a la vez, trampa, por minuto).
    - **(a) Recomendada:** sin crates; cuerpo 16 KB, 5 pedidos a la vez por campaña, 60 personas por minuto por campaña (120 pedidos por minuto, 2026-12-17: el parcial y el completo cuentan cada uno),
      ajustables por configuración. **Confirma los números.**
    - (b) Además, límite por IP (pide un crate de límites, p. ej. `tower_governor`, y saber la IP real detrás del proxy).
    - (c) Además, CAPTCHA de un tercero (servicio externo con sus políticas de datos).
12. **Teléfono.** Hoy la página pide 9 dígitos de Perú y manda `51XXXXXXXXX`; `contactos` exige E.164 con `+`.
    - **(a) Recomendada:** solo el receptor de landings convierte 9 dígitos a `+51`; si llega con `+`, lo respeta; `contactos`
      no cambia.
    - (b) Cambiar la regla de contactos para suponer `+51` (afecta a otros módulos).
    - (c) La página manda siempre `+` y selector de país (cambia el kit).
13. **Confirmación por WhatsApp con `EncolarPlantilla`.** Hace falta saber qué plantilla y con qué variables.
    - **(a) Recomendada:** un campo `plantilla_confirmacion` por campaña (nombre de una plantilla aprobada de chats) con las
      variables fijas `nombre`, `evento`, `fecha` y `sede`; se envía solo si el lead es nuevo, calificó y aceptó recibir mensajes;
      sin plantilla, no se envía.
    - (b) No enviar confirmación desde 024 (la dispara la inscripción de eventos).
14. **Permisos** (el frontend: Coordinación arma y publica, Gerencia ve, Marketing usa las publicadas, el Administrador conecta
    cuentas).
    - **(a) Recomendada:** `campanas:ver` (Gerencia, Marketing, Coordinación, Administrador), `campanas:manejar` (armar y
      editar: Coordinación y Administrador), `campanas:publicar` (publicar y terminar: Coordinación y Administrador),
      `landings:generar` (pedir diseño con IA, que gasta el cupo del plan: Coordinación y Administrador), `anuncios:ver`
      (Gerencia, Coordinación, Administrador) y `anuncios:manejar` (Administrador). Atención al cliente no ve campañas.
    - (b) Igual, pero Gerencia también arma y publica.
    - (c) Un solo permiso `campanas:manejar` para armar, publicar y generar.
15. **Entradas y planes de la landing** (hoy `planes[]` del brief, con `link_pago` de Hotmart o Niubiz).
    - **(a) Recomendada:** una tabla propia de la landing (`landing_planes`), como hoy; la pasarela real queda fuera. Unirla con
      `productos` es otra spec.
    - (b) Derivarlos de `productos` y `enlaces_pago` de la fase 5 (esos enlaces son por pedido y manuales).
16. **Datos de marca del kit** (ponentes, fotos, cifras, testimonios, Pixeles, redes, privacidad).
    - **(a) Recomendada:** tablas propias en `generador` (`plan.md` §4.4), con las fotos en `archivos`.
    - (b) Usar `recursos` del diseño (foto, logo, texto) y un JSON por marca para el resto: menos tablas, pero sin cifras ni
      testimonios con «aprobado».
17. **Cola de generación.** `ia_trabajos` está atada a `publicacion_id` y a la lámina.
    - **(a) Recomendada:** el generador tiene su propia tabla de generaciones y su trabajador (el mismo patrón supervisado), y llama
      a `ServicioIa` para cada pedido (turnos, cupo, `ia_ejecuciones` e `ia_llamadas` quedan igual). No toca `ia`.
    - (b) Generalizar `ia_trabajos` a una `referencia` (toca el módulo `ia` de otra sesión).

**C. Heredadas del borrador anterior (siguen vivas)**
18. **Contador de clics `/r?c=` (WF-27 de n8n).** **(a) Recomendada:** fuera; otra spec cuando se apague ese flujo. (b) Incluirlo.
19. **Landing pública sin sesión: ¿cómo se sabe de qué empresa es?** Las tablas tienen seguridad por fila.
    - **(a) Recomendada:** una tabla global mínima `campanas.landings_publicas (codigo, empresa_id, campana_id, dominio_url,
      ruta_url)` que se escribe al publicar y se borra al terminar, y un índice global `(plataforma, id_externo)` para ubicar la
      empresa de un aviso de Meta; sin datos personales. Suma tablas al diseño aprobado.
    - (b) El enlace lleva el slug de la empresa (`/l/{slug}/{codigo}`): cambia los enlaces que ya usan los anuncios.
20. **Cuántos módulos.** **(a) Recomendada: los cinco** (`anuncios`, `campanas`, `generador`, `webhooks`, `captacion`): `generador`
    depende de `campanas-api` y no al revés, así no hay ciclos. (b) Cuatro: `generador` dentro de `campanas`. (c) Seis: separar
    `landings` (versiones, revisión, medición, servir) de `campanas` (hay que romper un ciclo con una API más).
21. **Cómo se liga un formulario de Meta a una campaña.** **(a) Recomendada:** `campanas.campana_formularios_meta (campana_id,
    form_id, page_id)` que llena Coordinación; sin ella el lead entra «sin atribuir». (b) Averiguarlo con la Graph API
    (`ads_read`, más llamadas). (c) Atribuir a mano después.
22. **Qué se exige para publicar una campaña.** **(a) Recomendada:** lo de R11; la condición del bot queda como gancho (no se
    exige) hasta que exista el módulo del bot. (b) Exigirla ya: no se puede.
23. **`webhooks_recibidos` y otros avisos: retención y datos personales.** **(a) Recomendada:** copia exacta solo de avisos con
    firma válida; sin lectura por HTTP; un trabajador borra los procesados pasados **90 días** (el número lo confirmas tú); las
    etapas del recorrido y las pruebas recibidas, 180 días. (b) Guardar solo identificadores. (c) Sin límite.
24. **Secretos de Meta.** **(a) Recomendada:** el App Secret y el verify token en variables de entorno (`config::Config`) y
    `secreto_ref` apunta a una variable o archivo local mientras no haya gestor de secretos (se decide antes de desplegar). (b)
    Decidir el gestor ahora.

**Dependencias que NO son preguntas para ti (se acuerdan entre sesiones; se anotan para que no se olviden):** que
`RegistroLanding` lleve la vía del lead (`landing` o `formulario_meta`) o que exista una operación hermana para Lead Ads; el tipo de
`respuestas` y cómo se guarda una opción múltiple en `lead_respuestas`; `PreguntaId` en `kernel`; la API de inscripción de eventos que llama el receptor; una consulta de eventos para el embudo; y, de chats, `empresa_del_canal`. La ampliación de `archivos` (tipos `application/zip` y `text/html` y su tope) la hace la T0, porque ese módulo es nuestro. Detalle en `plan.md` §11 y §13.

## Aclarado (respuestas del dueño, 2026-12-16)
El dueño aprobó el plan completo en el chat y eligió **la opción recomendada de cada pregunta**, tal como está escrita arriba. Las
preguntas 1 a 7 aprueban crates y herramientas (versiones leídas con `cargo info`); las 8 a 24, las reglas.
1. **Plantillas:** `minijinja` 3.1.0 (Apache-2.0).
2. **HTML:** `scraper` 0.29.0 (ISC) y `lol_html` 3.0.3 (BSD-3-Clause).
3. **Navegador:** se **amplía `render`** con `POST /pagina/capturar` y `POST /pagina/sondear`, en una **spec aparte** de `render`.
4. **Accesibilidad:** `axe-core` 4.14.1 (MPL-2.0) dentro de `render`; solo avisa.
5. **Imágenes, video y zip:** `image` 0.25.10 (MIT o Apache-2.0) y `ffmpeg` del sistema; y `zip` 9.9.0 (MIT) para leer y escribir el paquete.
6. **JS de navegador:** archivos `.js` planos del repositorio, sin Node en el servicio; el servidor decide `calificado`.
7. **Skill `impeccable`:** su texto (`SKILL.md` y referencias de diseño) pasa al prompt del diseñador, sin los scripts.
8. **Versiones:** numeradas e inmutables de la misma landing (la aprobada se sirve hasta aprobar la nueva); sin variantes.
9. **Entrega por bloques:** B1 campañas y registro, B2 generador núcleo, B3 Meta simulado, B4 QA visual y molde, B5 subida de Systeme.io.
10. **Conversions API:** solo `Lead` y `CompleteRegistration` de un registro completo, calificado, no de prueba y con la privacidad aceptada, con datos en hash.
11. **Tope de pedidos:** sin crates; cuerpo 16 KB, 5 pedidos a la vez por campaña y **60 personas por minuto por campaña** (el dueño, 2026-12-17); como el parcial y el completo cuentan cada uno, el tope configurado es de **120 pedidos por minuto**.
12. **Teléfono:** solo el receptor de landings convierte 9 dígitos a `+51`; con `+` lo respeta; `contactos` no cambia.
13. **Confirmación por WhatsApp:** campo `plantilla_confirmacion` por campaña, variables `nombre`, `evento`, `fecha` y `sede`; solo si el lead es nuevo, calificó y consintió.
14. **Permisos:** `campanas:ver`, `campanas:manejar`, `campanas:publicar`, `landings:generar`, `anuncios:ver` y `anuncios:manejar`, con los roles base de `plan.md` §12.
15. **Planes de entrada:** tabla propia `landing_planes`, como hoy; la pasarela real queda fuera.
16. **Datos de marca del kit:** tablas propias en `generador`, con las fotos en `archivos`.
17. **Cola de generación:** tabla propia `generaciones` y su trabajador; no se toca `ia`.
18. **Contador `/r?c=`:** fuera de esta spec.
19. **Empresa de una landing pública:** tabla global `landings_publicas` (y `cuentas_externas` para los avisos de Meta), solo con identificadores.
20. **Módulos:** los cinco (`anuncios`, `campanas`, `generador`, `webhooks`, `captacion`).
21. **Formulario de Meta a campaña**. Actualización del dueño del 18 de diciembre. Sin vínculo, conservar el aviso hasta 90 días y reprocesarlo al vincular una campaña con consentimiento. Véanse R32 y A37.
22. **Publicar una campaña:** lo de R11; la condición del bot queda como gancho (no se exige).
23. **Retención:** avisos de webhooks procesados, 90 días; etapas del recorrido y pruebas recibidas, 180 días; solo copia exacta de avisos con firma válida.
24. **Secretos de Meta:** App Secret y verify token en variables de entorno (`config::Config`); `secreto_ref` apunta a una variable o archivo local; el gestor de secretos se decide antes de desplegar.

**Sigue por acordar entre sesiones (no es del dueño):** la lista del párrafo «Dependencias que NO son preguntas para ti», arriba, y la
**spec aparte de `render`** (respuesta 3), que se abre antes de la tarea T10.

## Regla de tablas del dueño (2026-12-16): cambia el plan y reabre seis respuestas
El mismo día el dueño dictó: **mandan las tablas definidas al inicio (`docs/bd/modelo.txt` y `bd.sql`), todo conectado, sin huecos y bien normalizado, y ya no se crean más tablas.** El plan 024 §4 se
rehízo: de 34 tablas nuevas pasó a **13** (9 del diseño, 1 fuera del diseño y 3 de auditoría); la tabla de las 34 está en `plan.md` §4.4. Por eso las respuestas 8, 15, 16, 17, 19 y 21 se **aplican de otra
forma** (versiones, planes, datos de marca, cola de generación, índice global y formulario de Meta, sin tabla propia). Se aplicaron además los acuerdos con la sesión «crm backend» (su spec 027): cada landing
declara qué cubre su casilla de consentimiento (finalidad `promociones` o `recordatorios`, canal `whatsapp` o `email`), se lee del servidor y sin al menos una no se publica; quien se dio de baja y vuelve
a marcar queda aceptado otra vez; `id_externo` es el `registro_id` en la landing y el `leadgen_id` en el formulario de Meta; las oportunidades nacen sin asesor; los interesados viven en seguimiento **sin
tablas nuevas y sin API todavía**; y la firma final de `RegistrarDesdeLanding` **ya llegó** (rama `feature/registro-landing`, commit `bb19809`, en revisión). El chatbot lo lleva el dueño aparte y se está quitando de `main`: la 024 no depende de él.

## Respuestas del dueño a las excepciones (2026-12-16)
25. **X1 · Versiones numeradas de la landing:** **sin tabla.** Basta la página en edición y la última aprobada (`landings.archivo_id` y `archivo_aprobado_id`).
26. **X2 · Hallazgos de la revisión:** **sí, se crea `landing_hallazgos`: una de las dos tablas fuera del diseño.** Clave foránea a su landing, quién descartó → `usuarios.usuarios (id)` y `CHECK` de que descartar lleva quién,
    cuándo y motivo. La revisión misma (estado, huella, cuándo) va en columnas de `landings`, no en `jsonb` ni en otra tabla.
27. **X3 · Varios planes de entrada:** **sin tabla.** Una sola entrada por landing; si un evento necesita VIP, es otro producto con su campaña.
28. **X4 · Recorrido propio de la landing:** **sin tabla.** Basta el Pixel de Meta; se quita `POST /l/<código>/etapas`.
29. **X5 · Ubicar la empresa de un código público o un `page_id` sin sesión:** **política de lectura** (decisión técnica del coordinador, con el precedente de `conversaciones.linea_del_cliente`): solo deja ver la fila
    cuyo código se fijó en la transacción, y solo en `campanas`; el `page_id` lo resuelve chats con `empresa_del_canal` (ver ajustes de abajo). Sus pruebas de seguridad están en `plan.md` §4.8 (A52 y A63).

## Tres ajustes del dueño (2026-12-16)
- **`ia` es del dueño:** `ia_trabajos.campana_id` (con su clave foránea), `publicacion_id` nulo y el `CHECK` de que un trabajo tiene **exactamente uno** de los dos entran en la **T0 de la 024**, encima de la rama
  `fix/claves-foraneas-46`, que hoy pone las claves foráneas de `ia`. **Ajustado el 2026-12-21 (issue #54, «conectarlo de verdad»):** el «exactamente uno» no
  admitía un trabajo de publicación aún sin publicación; ahora la columna `para` dice de quién es el trabajo y el `CHECK` pide, para una campaña, `campana_id`
  y `publicacion_id` vacío, y para una publicación, `campana_id` vacío (ver `plan.md` §4.3 y la migración `ia` 0009).
- **Editar preguntas** (R7, A47 a A50 y A62): en `borrador` se editan en su sitio; desde que se publica por primera vez, toda edición retira la pregunta y crea otra (columna `retirada_en`, sin tabla); se **descartó** consultar si tiene respuestas, porque entre la consulta y la edición puede entrar una.
- **Sin chatbot:** la 024 no depende de `/v1/bot`, `client_id`, el estado «bot» ni las calificaciones; los envíos quedan en cola sin salir hasta que se conecte WhatsApp (R26, A53).

## Pregunta 30 contestada: registro parcial (dueño, 2026-12-16): opción (b)
Quien deja sus datos y no termina **se guarda ya como lead normal**. La casilla de consentimiento pasa al **primer paso**, con los datos de contacto; sin casilla marcada no se manda ni se guarda nada. El mismo `registro_id` llega
primero con `completo = false` y después con `completo = true`, y completa el mismo lead. La inscripción, la Conversions API y la confirmación por WhatsApp salen solo al completarse, una sola vez. Un parcial repetido o tardío
no cambia nada. Escenarios A25 y A54 a A61; cambio en el kit y su JS en R38 y `plan.md` §7. Firma real de seguimiento en «Reparto» y R26 (`bb19809`).

## Ajustes de la sesión «crm backend» (2026-12-16)
- **Editar preguntas:** se descartó `pregunta_tiene_respuestas`; manda el estado de la campaña (R7).
- **`page_id`:** chats da `conversaciones_api::empresa_del_canal(plataforma, id_externo)`, que se llama solo después de comprobar la firma; no hay política sobre `canales`. La política por código queda solo en `campanas`
  y su puerto devuelve solo ids (X5, A52 y A63).
- **`archivos` es nuestro (del dueño):** sus tipos nuevos (`application/zip`, `text/html`) y su tope entran en la T0, como `ia`.

## Historial del Pixel (dueño, 2026-12-17)
El dueño aprobó **guardar el historial por hora del Pixel**: la **segunda y última tabla fuera del diseño** de la 024, **una sola** (`pixel_conteos`); el estado de la lectura sale de ella, de un cerrojo en el Pixel y de la auditoría. Los Pixels viven en un solo
lugar (`recursos` tipo `pixel_meta`, que ahora crea el módulo `anuncios`, para que no haya ciclos). La lectura periódica vuelve como hoy (R29, A71 a A75). La cuenta final es de **14 tablas**: 9 del diseño, 2 fuera del diseño y 3 de auditoría.

## Pregunta 31 contestada (dueño, 2026-12-17): el consentimiento de un lead de Meta lo declara la campaña
La opción recomendada: al crear una campaña con formulario de Meta, el equipo copia el texto que puso en Meta y marca qué cubre; va en la fila de `landings` sin página (con su titular y descripción de campaña, `registro = formulario` y sin archivo),
sin tabla nueva. Sin esa declaración, la campaña no recibe leads de Meta. Un aviso de una campaña que no lo declaró queda con su motivo visible y se reprocesa cuando se declare, dentro de los 90 días (R32, A79 a A83).

## Ajustes con la sesión «crm backend» sobre la firma `bb19809` (2026-12-17)
- **`utm_term: Option<String>` entra a `OrigenLanding`:** ya no se pierde; se manda con el resto del origen.
- **El comentario de `IdExternoDeOtroRegistro`** lo corrige seguimiento de su lado (lo reintenta la página, no el receptor).
- **Marca archivada:** el registro se acepta y el lead se guarda; solo se rechaza una marca inexistente o de otra empresa (`DatoInvalido { campo: marca_id }`). Nada de la 024 lo contradice: el receptor toma la marca de la campaña y no la compara con su estado.
- **Quien ya tenía una oportunidad abierta de esa marca y vuelve a registrarse:** seguimiento deja una nota en su historial dentro de `registrar()`; el receptor no hace nada ni la duplica.
