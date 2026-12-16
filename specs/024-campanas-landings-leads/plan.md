# 024 · Plan técnico: migración a Rust de campañas, landings y generador

**Estado:** aprobado por el dueño el 2026-12-16 (eligió la opción recomendada de cada pregunta de `spec.md`); el código espera a la
fase 5 en `main`. Si una respuesta cambia, se cambia solo la sección que se indica. Mandan
`arquitectura.md` (hexagonal, ARCH-01 a ARCH-08, §7 SOLID, §8 CQRS ligero), `no-inventar.md` y `stack-tecnologico.md`.
**Crates nuevos: los aprobados el 2026-12-16** (sección 17); los únicos ya aprobados que se pasan a dependencia directa son `hmac` 0.13.0,
`sha2` 0.11.3 y `hex` 0.4.3. Sin crates nuevos se usan `axum`, `tower-http`, `sqlx`, `serde`, `serde_json`, `time`, `uuid`,
`thiserror`, `tracing`, `tokio`, `reqwest` (por `plataforma::cliente_http`), `rig-core` (solo en `ia-outbound`), `base64` y
`schemars` (ya llega por Rig; si se necesita directo se pide).

## 1. Fuentes
- **Lo que se migra** (`~/Documentos/CRM/renaser-crm`, `main` 96d36777, solo lectura): `landing-service/{contratos,agente,sitio,panel}`
  (`contratos/src/{brief,evento,marca,embudo,cuestionario,registro,generar,ajustes}.ts`, `contratos/KIT.md`,
  `agente/src/{index,disenar,prompt,permisos,guardia,medios,referencias,fuentes,animaciones,fotos-molde,imagenes,hoja,parecido,qa-visual,exportar,versiones}.ts`,
  `agente/src/prompt-sistema.md`, `agente/src/revisar/*`, `sitio/src/kit/*` con `registro/motor.ts` y `CONTRATO-REGISTRO.md`,
  `panel/src/*`); `src/main/java/.../campanas/*`, `intake/*`, `landingclient/*`; migraciones `V17`, `V35`, `V36`, `V51`, `V52`, `V54`, `V55` y
  `V65`; `specs/Done/033-landings-por-pasos` y `specs/Draft/010-generador-landings`. Informe del explorador:
  `/tmp/claude-1000/s/515241949006/scratchpad/explorador-landings/informes.txt` (generador-landings.html y del-evento-al-bot.html). No se
  abrieron `.env`, credenciales ni `vault/`.
- **Del nuevo backend:** `docs/bd/modelo.txt` y `bd.sql` (`integraciones` :36, `cuentas_anuncios` :39, `leads` :61, `lead_respuestas` :65,
  `campanas` :117, `landings` :120, `landing_pasos` :123, `formulario_preguntas` :126, `archivos` :213, `webhooks_recibidos` :216); spec 020
  (fase 5, rama `feature/fase-5-plan`); spec 012 y `modules/ia` (`ServicioIa`, `Tarea`, `ErrorIa`); `modules/archivos`
  (`GuardarArchivo`, `LeerArchivo`); `modules/ia/outbound/examples/servicios_falsos.rs` (patrón de servicios falsos).
- **Documentación oficial** que se lee **antes** de la tarea que la usa (el plan no escribe nombres de campos ni funciones que no
  se hayan visto): Meta (webhooks, Lead Ads Retrieval, Conversions API, lectura de estadísticas de un Pixel); `hmac` 0.13.0 /
  `digest` 0.11.3 (`Mac::verify_slice`); `rig-core` 0.47.2; y la de cada crate que apruebes (preguntas 1 a 5).

## 2. Qué pieza del generador se reemplaza en Rust, y con qué
«Resuelve el stack» = lo cubre lo ya aprobado o la biblioteca estándar. Donde no, la fila remite a una **pregunta** (con
opciones, versión, licencia y alternativa de `render`).

| Pieza de hoy (Node) | En Rust | Dónde vive | ¿Lo resuelve el stack? |
|---|---|---|---|
| Contratos con `zod` (brief, evento, marca, cuestionario, embudo, registro, ajustes) | Tipos de dominio con constructor validado (`Slug`, `Sesion`, `Plan`, `Embudo`, `Cuestionario`, `EnvioRegistro`, `Ajuste`), `serde` | `campanas-domain`, `generador-domain`, `captacion-domain` | Sí (`serde`, `serde_json`, `thiserror`) |
| Kit de 21 componentes Astro + `Base`, `Pie`, `Privacidad` | **Plantillas**: una macro por componente, con las mismas variables `--rn-*` y los mismos `data-kit`/`data-seccion` | `generador-outbound/kit/` (texto embebido con `include_str!`) | **No:** motor de plantillas, **pregunta 1** |
| Contexto `Astro.locals.rn` (evento, marca, cuestionario, página, base, `medio()`) | Estructura `ContextoDePagina` que se pasa a la plantilla | `generador-application` | Sí |
| Astro build (rutas, `base`, optimización de imágenes, Tailwind 4, nombres con hash) | Un **renderizador propio**: recorre las páginas, pone la `base`, copia los recursos con nombre por contenido (SHA-256) y deja CSS plano (el diseño de la IA es CSS propio, sin Tailwind) | `generador-application::exportar` | Parcial: SHA-256 con `sha2` sí; plantillas y zip, preguntas 1 y 5 |
| JS de navegador del kit (motor del cuestionario, Pixel y etapas, cuenta regresiva, `.ics`, fachada de video, calificar) | **Archivos `.js` planos** copiados al kit; no es Rust | `generador-outbound/kit/js/` | **No:** **pregunta 6** |
| Agente de diseño (Codex SDK, `gpt-6.1-sol`, sandbox, 120 pasos, skill `impeccable`) | **Arnés por rondas** sobre `ServicioIa::texto` (`Tarea::Texto`): el modelo devuelve archivos; el código valida, guarda y revisa (sección 5) | `generador-application::disenar` | Sí (`ia-api`); la skill, **pregunta 7** |
| `permisos.ts` y `guardia.ts` (qué puede escribir el agente; deshacer lo prohibido) | Lista de rutas permitidas **antes** de guardar; no hay disco ni comandos que deshacer | `generador-domain::RutasPermitidas` | Sí |
| `prompt-sistema.md` (250 líneas), `PRODUCT.md`, `DESIGN.md`, `KIT.md` | Prompts versionados como texto, `include_str!` como en publicaciones | `generador-outbound/prompts/` | Sí |
| Cola y panel Fastify (`cola.ts`, `estado.ts`, `/api/trabajos/:id`) | Tabla `generaciones` y trabajador supervisado (patrón de `notificaciones-inbound` y `trabajador_publicaciones.rs`) | `generador-inbound`, `apps/api` | Sí; cola propia: **pregunta 17** |
| Medios: `sharp` (WebP 2000 px, sin EXIF) y `ffmpeg` (720 p, póster) | `image` + `ffmpeg` del sistema | `generador-outbound::medios` | **No:** **pregunta 5** |
| Hoja de contactos de fotos para el modelo | Mosaico en una sola imagen que se manda como `ImagenEntrada` | `generador-outbound::hoja` | Pregunta 5 |
| Referencias: capturas con Playwright, ficha del molde, animaciones | Capturas y sondeo por el **navegador**; la ficha y el resumen se arman en Rust | `generador-outbound::referencias` | **No:** navegador, **pregunta 3** |
| Fuentes del molde (Google Fonts) | `cliente_http` con lista de dominios permitidos | `generador-outbound::fuentes` | Sí |
| Fotos del ponente al estilo del molde (Codex `image_gen`) | `ServicioIa::imagen` (puente `chatgpt`), con referencias de identidad y composición | `generador-application::fotos_molde` | Sí (spec 012) |
| Revisión (Playwright + `axe-core`): 20 controles | Cada control es una función de dominio que decide con datos; las medidas las toma el navegador (sección 6) | `generador-application::revisar` | **No:** **preguntas 3 y 4** |
| QA visual con IA | `ServicioIa::texto` con `Tarea::Analisis` y capturas como `ImagenEntrada`; salida con esquema | `generador-application::qa_visual` | Sí |
| Comparación con el molde y `parecido` (distinto del último evento) | Cuentas simples en Rust (fuente, paleta, secciones; huella del `tema.css` contra la última landing de la marca) | `generador-domain` | Parcial: montaje con `image` (pregunta 5) |
| Exportar zip con Pixel real y `base` | Zip en memoria y guardado en `archivos` | `generador-outbound::zip` | **No:** `zip`, **pregunta 5** |
| Versiones (`versiones.ts`) | `landing_versiones` en base (pregunta 8) | `campanas` | Sí |
| Editor visual (`ajustes.json`, reglas CSS cerradas) | Tabla de ajustes y el mismo generador de CSS, con la misma lista de propiedades y filtro de valores | `generador-domain::ajustes` | Sí |
| Cuestionario propuesto por IA (`panel/src/ia.ts`) | `ServicioIa::texto` con esquema del cuestionario | `generador-application::cuestionario_ia` | Sí |
| Panel y puente con el CRM (`GeneradorLandingsHttp`) | **Desaparecen:** el generador es un módulo del mismo servicio; la pantalla la hace el frontend | — | Sí |
| `basic_auth` compartido del panel | OIDC y permisos por empresa | `identidad`, `kernel::Permiso` | Sí |

Del lado CRM (Java):

| Pieza de hoy | En Rust | Dónde |
|---|---|---|
| `campana`, `campana_variante`, `campana_version` | `campanas`, `landings` (una por campaña), `landing_versiones` | `campanas` |
| `campana_revision`, `campana_hallazgo`, detectores, `RevisorIa` | `landing_revisiones`, `landing_hallazgos`; detectores de dominio puros; juez con `ServicioIa` | `campanas-domain`, `campanas-application` |
| `MontadorLanding`, `GuionRegistro` | Montaje con `lol_html` (pregunta 2) y el guion único de registro (JS plano) | `campanas-outbound` |
| `PasosDeLanding`, `campana_paso`, `campana_marca_prueba`, `campana_prueba_recibida` | `landing_pasos`, `landing_comprobaciones`, `marcas_prueba`, `pruebas_recibidas` | `campanas` |
| `campana_etapa`, `campana_medicion`, `campana_publicada`, `GuionMedicion` | `landing_etapas`, `landing_medicion`, `landing_visitas`; `medicion.js` | `campanas` |
| `LecturasMeta`, `meta_pixel_conteo`, `meta_pixel_lectura` | Igual, contra la Graph API **simulada** | `anuncios` |
| `campana_atribucion`, `EmbudoCampanas` | `atribuciones` y consulta de embudo | `campanas` |
| `POST /api/intake` y `registro.ts` (Systeme.io) | **Un solo** `POST /l/{codigo}/registro` | `captacion` |
| `Sitios.java`, `LandingPublicaController`, `AlmacenLandings` | Servir desde el zip de `archivos`, con caché | `campanas-inbound` |

## 3. Módulos y crates (pregunta 20: los cinco)
Cada uno con la forma de `contactos` y `seguimiento`; el que no tiene consultas propias omite `inbound` o `api`.

| Módulo (esquema) | Responsabilidad | Depende de (solo por su `api`) |
|---|---|---|
| `anuncios` (`anuncios`) | cuentas que anuncian, integraciones, Pixeles, lectura del Pixel, cola de la Conversions API y ubicar la empresa de un `page_id` | `empresas-api`, `webhooks-api` (registra el procesador de Lead Ads en `captacion`, no aquí) |
| `campanas` (`campanas`) | campañas, landing, cuestionario, pasos y comprobaciones, versiones, revisión y hallazgos, subida y montaje, medición y etapas, atribución, embudo, servir `/l/…` | `empresas-api` (marca), `anuncios-api` (cuenta conectada y Pixel), `archivos-api`, `ia-api` (juez), `ventas-api` y `eventos-api` (producto y fechas) |
| `generador` (`generador`) | datos de marca del kit, medios, referencias, diseño con IA, revisión con navegador, QA visual, fotos con IA, empaquetado, ajustes del editor, generaciones | `campanas-api` (publicar una versión), `ia-api`, `archivos-api`, `empresas-api` |
| `webhooks` (`webhooks`) | receptor común de proveedores: verificar, guardar una vez, despachar, purgar | `kernel`, `plataforma` |
| `captacion` (`captacion`) | receptor único de registro, tope de pedidos, procesador de Lead Ads, envío a la Conversions API | `campanas-api`, `anuncios-api`, `seguimiento-api`, `eventos-api`, `conversaciones-api`, `webhooks-api` |

**Sin ciclos** (los comprueba `architecture-tests`, A43): `generador → campanas-api`; `campanas → anuncios-api, archivos-api, ia-api,
ventas-api, eventos-api`; `captacion → campanas-api, anuncios-api, seguimiento-api, eventos-api, conversaciones-api, webhooks-api`;
`seguimiento → campanas-api` (solo para nombrar la campaña de un lead); `seguimiento` **no** depende de `captacion`. La landing
pública y el receptor viven en `campanas` y `captacion` justamente para que `campanas ↔ seguimiento` no formen un ciclo. Si la
pregunta 20 es (c) (seis módulos), `landings` se parte de `campanas` y `campanas` lee su estado por una API más.

Rig vive solo en `ia-outbound` (ARCH-01): `generador-application` pide texto e imágenes por `ia-api::ServicioIa` y no conoce proveedor,
cuenta ni modelo. El generador **no** importa Axum, SQLx ni el navegador en `domain` ni `application`.

**Orden de migración en `apps/api`:** `empresas`, `usuarios`, `identidad`, `notificaciones`, `archivos`, `ia`, `contactos`, `seguimiento`,
`conversaciones`, `ventas`, `eventos`, **`anuncios`, `campanas`, `webhooks`, `captacion`, `generador`** (el orden real de los anteriores
se copia de `apps/api` al abrir T0). **Depende de la fase 5 en `main`** (`productos`, `fechas_evento`, `eventos`, `inscripciones`) y de
`RegistrarDesdeLanding` en `main` (o de su doble hasta entonces). Cuando existan, las migraciones de `seguimiento` (claves foráneas de
`campana_id` y `pregunta_id`) y de `publicaciones` (`campana_id`) las escriben quienes llevan esos módulos (sección 13).

## 4. Base de datos
Todas con `ENABLE` y `FORCE ROW LEVEL SECURITY` y la política `por_empresa` (`empresa_id = NULLIF(current_setting('app.empresa_id',
true), '')::uuid`), como `usuarios`, `contactos` y `seguimiento`, salvo las **tres globales** de 4.6. `crm_app`: `SELECT, INSERT, UPDATE`
donde hace falta; nadie borra, salvo las purgas indicadas. Cada suma al diseño aprobado va marcada **[SUMA]** o **[CAMBIO]** y se anota
en el comentario de su migración. Las claves foráneas a otro módulo son compuestas con `empresa_id` solo si la tabla destino tiene
`UNIQUE (empresa_id, id)`; si no, van sin clave foránea (como hizo seguimiento). Las auditorías usan la forma común (spec 013).

### 4.1 `anuncios` (`0001_anuncios.sql`)
- `integraciones` y `cuentas_anuncios`: columnas de `bd.sql:112-139`. `secreto_ref` apunta al secreto y **ninguna ruta lo devuelve**.
  **[CAMBIO]** `UNIQUE (plataforma, id_externo)` global pasa a `UNIQUE (empresa_id, plataforma, id_externo)`; el ruteo global lo hace 4.6.
- `pixeles` **[SUMA]**: `marca_id`, `pixel_id` (10 a 20 dígitos), `nombre`, `por_defecto` (solo uno por marca). Reemplaza `marca.pixels`.
- `pixel_conteos` **[SUMA]** (`meta_pixel_conteo` de V51): `pixel_id`, `evento`, `hora`, `conteo`, `leido_en`; clave `(empresa_id, pixel_id, evento, hora)`.
- `pixel_lecturas` **[SUMA]** (`meta_pixel_lectura`): `pixel_id`, `nombre`, `primera_lectura`, `ultima_lectura`, `ultima_ok`, `leido_hasta`,
  `resultado`, `motivo`, `leyendo_hasta` (el cerrojo de una sola lectura por Pixel).
- `conversiones_meta` **[SUMA]** (la cola de la Conversions API): `campana_id`, `pixel_id`, `evento` (`Lead` o `CompleteRegistration`),
  `event_id` (el del navegador), `ocurrio_en`, `cuerpo jsonb` (datos de contacto **ya en hash** y `fbp`/`fbc`; la IP y el agente de usuario
  solo mientras no se envía), `estado` (`pendiente`, `enviada`, `fallida`), `intentos`, `proximo_intento_en`, `error` corto; `UNIQUE
  (empresa_id, pixel_id, evento, event_id)`. Al enviarse, `cuerpo` se vacía.
- `auditoria` con la forma común.

### 4.2 `campanas` (`0001_campanas.sql`)
- `campanas` (`bd.sql:430-446`): **[SUMA]** `version integer`, `actualizado_en`, `plantilla_confirmacion text?` (pregunta 13); `codigo UNIQUE`
  global y con `CHECK (codigo ~ '^[0-9a-hjkmnp-tv-z]{8}$')`; `termina_en >= inicia_en`; `char_length(frase) BETWEEN 1 AND 200`.
  `producto_id` y `fecha_evento_id`: claves foráneas compuestas a `ventas.productos` y `eventos.fechas_evento` (hay fase 5 en `main`).
- `landings` (`bd.sql:449-457`, clave `(empresa_id, campana_id)`: **una por campaña**): **[SUMA]** `origen` (`generador` o `subida`),
  `filtro boolean`, `puntaje_minimo int?`, `titulo_cuestionario`, `intro_etiqueta`, `intro_texto`, `version_cuestionario int`,
  `version_vigente int?`, `version_aprobada int?`, `dominio_url text?` y `ruta_url text?` (par único por empresa; 2 a 80 caracteres la ruta),
  `direccion text?` (la de una página en otra web), `mapeo jsonb`, `mapeo_aprobado jsonb?`, `aprobada_en`, `publicada_por uuid?`.
  `publicada_en` es del diseño. **No** se migra `publicada_antes` de V65 (solo servía a las landings anteriores a los pasos).
- `landing_pasos` (`bd.sql:458`): `paso IN (pagina, revision, medicion, enlace, aprobar, comprobar)`; una fila por paso hecho, con quién y cuándo.
  Los pasos 1 a 3 **se calculan**; la tabla guarda los que el CRM no puede deducir (4, 5 y 6).
- `landing_comprobaciones` **[SUMA]**: `clave` (`abrio`, `meta`, `prueba`), `ok_en`, `por` (`CRM`, o la persona), `detalle`; reemplaza las
  columnas `se_abrio_en`, `meta_entro_*` y `prueba_en` de `campana_paso`.
- `landing_versiones` **[SUMA]** (`campana_version`): `numero`, `archivo_id` (el zip o el HTML en `archivos`), `huella`, `bytes` (≤ 5 MB un HTML,
  ≤ 30 MB un zip), `tipo` (`sitio` o `html`), `opciones jsonb` (las del selector de sesión de una página subida), `deteccion jsonb`, `medicion
  jsonb`, `generacion_id?`, `subido_por`, `creado_en`; `UNIQUE (empresa_id, campana_id, numero)`; inmutable.
- `landing_revisiones` y `landing_hallazgos` **[SUMA]** (`campana_revision`, `campana_hallazgo`): mismos estados y reglas (`EN_CURSO`,
  `SIN_HALLAZGOS`, `CON_HALLAZGOS`, `NO_DISPONIBLE`; severidad `bloqueante` o `aviso`; origen `determinista` o `ia`; estado `abierto`, `descartado`,
  `resuelto`); `CHECK` de que descartar exige motivo, quién y cuándo; el hallazgo del formulario no se descarta (regla de dominio y `CHECK`).
- `formulario_preguntas` (`bd.sql:466`) **[CAMBIO]**: el diseño tiene `tipo IN (texto, opcion, numero)`; aquí **los diez tipos** del cuestionario de
  hoy, más `clave` (el id estable de la pregunta, por ejemplo `situacion`), `version_cuestionario`, `paso_orden`, `paso_titulo`, `ayuda`,
  `placeholder`, `palabra` (solo `palabra_clave`); `UNIQUE (empresa_id, campana_id, version_cuestionario, clave)`. Cada cambio publicado crea
  filas nuevas (otra versión); las viejas se quedan porque `lead_respuestas.pregunta_id` apunta a ellas.
- `formulario_opciones` **[SUMA]**: `pregunta_id`, `orden`, `texto`, `descalifica boolean`, `puntos int`; `CHECK` de que `opcion_unica` y
  `opcion_multiple` tienen al menos 2.
- `landing_planes` **[SUMA]** (pregunta 15): `slug`, `nombre`, `precio numeric(12,2)`, `moneda IN ('PEN','USD')`, `incluye text[]`, `link_pago text?`, `destacado`.
- `landing_medicion` **[SUMA]** (`campana_medicion`): `pixel_id?`, `pixel_origen`, `prefijo`, `etapas jsonb` (hasta 7), `revision int`;
  el nombre de evento de cada etapa no pasa de 50 caracteres.
- `landing_visitas` **[SUMA]** (`campana_publicada`): `dominio`, `ruta`, `pixeles`, `ultima_visita`.
- `landing_etapas` **[SUMA]** (`campana_etapa`): `version`, `visita uuid`, `evento`, `nombre`, `orden`, `disparador`, `utm_*`; `UNIQUE (empresa_id,
  campana_id, visita, evento)`; **sin dato de la persona**; purga a los 180 días (pregunta 23).
- `marcas_prueba` y `pruebas_recibidas` **[SUMA]** (`campana_marca_prueba`, `campana_prueba_recibida`): la marca (opaca, aleatoria), `vence_en`, quién
  la pidió; la prueba recibida guarda campaña, hora y dominio, **nunca nombre, teléfono ni correo**.
- `atribuciones` **[SUMA]** (`campana_atribucion`): `contacto_id` (sin clave foránea: es de otro módulo), `campana_id`, `canal IN (landing,
  formulario_meta, whatsapp)`, `primera`, `desde_terminada`, `utm jsonb`, `fbclid`, `fbp`, `fbc`, `creado_en`; `UNIQUE (empresa_id,
  contacto_id, campana_id)`. La escriben el receptor y, para el canal `whatsapp`, chats por `campanas-api`.
- `textos_consentimiento` **[SUMA]**: `version`, `texto`, `vigente`; el servidor toma de aquí el texto y no del cuerpo del registro (R25).
- `campana_formularios_meta` **[SUMA]** (pregunta 21): `campana_id`, `form_id`, `page_id`; clave `(empresa_id, form_id)`.
- `auditoria` con la forma común.

### 4.3 `captacion` (`0001_captacion.sql`)
- `registros_recibidos` **[SUMA]**: `registro_id uuid`, `completo boolean`, `campana_id`, `recibido_en`, `calificado_servidor`, `calificado_navegador`,
  `puntaje`, `resultado` (`lead_creado`, `ya_existia`, `prueba`, `rechazado`), `lead_id?`; `UNIQUE (empresa_id, registro_id, completo)`;
  **sin nombre, teléfono ni respuestas** (esos datos son del lead, en seguimiento). Es la memoria de idempotencia del receptor único.
- `topes_de_registro` **[SUMA]**: `campana_id`, `ventana` (minuto), `cantidad`; clave `(empresa_id, campana_id, ventana)`; se incrementa con
  `INSERT … ON CONFLICT DO UPDATE` y se limpia con el trabajador de purga.

### 4.4 `generador` (`0001_generador.sql`)
- `marcas_kit` **[SUMA]** (por marca: `whatsapp_consultas`, `whatsapp_mensaje`, `redes jsonb`, `dominios_propios text[]`, `embudo jsonb` por defecto,
  `privacidad_url?`, `privacidad_texto`, `privacidad_borrador`). Reemplaza `marca.json` (pregunta 16).
- `ponentes` y `ponente_fotos` **[SUMA]**: `slug`, `nombre`, `cargo`, `bio`, `ia_autorizada`; las fotos son `archivo_id` en `archivos`.
- `cifras` y `testimonios` **[SUMA]**, con `aprobada` o `aprobado`: solo las aprobadas llegan a una landing.
- `plantillas_cuestionario` **[SUMA]**: las dos de hoy (`alquimia-filtro` y `alto-rendimiento`) como datos; guardar un cuestionario que funcionó
  como plantilla es una mejora que entra.
- `referencias_marca` **[SUMA]**: las tres de la marca que siempre se pasan al diseñador (capturas PNG en `archivos`).
- `medios_evento` **[SUMA]**: lo que sube el equipo (fotos del ponente y del público, videos, Vimeo) y su grupo (`ponente`, `grupal`, `video`, `ia`).
- `generaciones` **[SUMA]**: `campana_id`, `numero`, `estado` (`en_cola`, `en_curso`, `espera_cupo`, `listo`, `fallo`, `cancelado`), `etapa`, `brief jsonb`,
  `informe jsonb` (controles, avisos, rondas, tokens), `causa` (`sin_saldo`, `clave`, `saturado`, `tope`), `clave` (idempotente), `arrendado_hasta`,
  `siguiente_intento_en`, `solicitado_por`, `version_resultante`. Es la cola propia (pregunta 17).
- `diseno_archivos` **[SUMA]**: `generacion_id`, `ruta`, `contenido text` (tope por archivo); es el «disco» del diseño, con el que se retoma, se piden cambios
  y se compara contra el último evento (`parecido`).
- `ajustes` **[SUMA]**: `campana_id`, `definicion jsonb` (hasta 800 reglas), `version`.
- `fotos_ia` **[SUMA]**: `campana_id`, `ponente_id`, `archivo_id`, `estado` (`propuesta`, `aprobada`, `descartada`), `aprobada_por`.
- `auditoria` con la forma común.

### 4.5 `webhooks` (`0001_webhooks.sql`)
- `webhooks_recibidos` (`bd.sql:829-838`): `UNIQUE (proveedor, id_externo)`; **sin seguridad por fila** (global en el diseño); `empresa_id` nulo hasta
  saberlo. **[SUMA]** `tipo`, `intentos smallint`, `proximo_intento_en`. `crm_app`: `SELECT, INSERT, UPDATE, DELETE` (la purga); ninguna ruta HTTP la lee;
  índice parcial de pendientes. `contenido jsonb` es la copia exacta, solo de avisos con firma válida.

### 4.6 Las tres tablas globales (solo identificadores, sin seguridad por fila; pregunta 19)
`webhooks_recibidos`, `campanas.landings_publicas (codigo, empresa_id, campana_id, dominio_url?, ruta_url?)` y `anuncios.cuentas_externas
(plataforma, id_externo, empresa_id)`. Se llenan en la misma transacción que la cosa que indexan (publicar, conectar una cuenta) y se
borran al terminar o desconectar. `crm_app` tiene sobre ellas solo lo mínimo.

### 4.7 De lo que depende (fase 5, spec 020) y de seguimiento
`ventas.productos` (precio, moneda y marca), `eventos.eventos`, `eventos.fechas_evento` (ciudad, sede, fecha, horas, cupos, QR) e `inscripciones`;
de seguimiento, `leads` y `lead_respuestas` (`pregunta_id → formulario_preguntas`): **esta spec no escribe en ellos**.

## 5. El agente de diseño (arnés por rondas)
**Principio** (spec 012 §7): «la IA no hace, el sistema ejecuta». El modelo solo devuelve texto; el arnés valida y guarda.
- **Una ronda** es una llamada a `ServicioIa::texto` con `Tarea::Texto`: `instrucciones` = el prompt del diseñador (el `prompt-sistema.md` migrado,
  el contrato del kit sin lo de coordinación, `PRODUCT.md` y `DESIGN.md` de la marca); `entrada` = JSON con el brief, las secciones posibles y sus
  avisos, los medios disponibles, las fichas de referencia y del molde, el diseño actual (`diseno_archivos`), el resultado de la última revisión y,
  si hay, los hallazgos del QA; `imagenes` = la hoja de fotos y hasta 3 capturas (primera pantalla de celular y escritorio, o las de una página donde
  algo falló); `esquema_json` = `{ resumen, archivos: [{ ruta, contenido }] }`.
- **Qué hace el arnés con la respuesta:** 1) valida el JSON (un reintento si es inválido, como `Sesion::redactar` de publicaciones); 2) rechaza toda ruta
  fuera de `tema.css`, `landing/`, `<variante>/`, `secciones/`, `registro/Cabecera` y `gracias/` (nunca el kit, `evento` ni `cuestionario` ni los ajustes);
  3) comprueba que cada plantilla compila y que **solo llama a las macros del kit** (los datos no se escriben a mano); 4) guarda en `diseno_archivos`;
  5) corre la revisión (sección 6); 6) si falla un control que bloquea, abre otra ronda con la lista, hasta el tope.
- **Topes** (configuración; arrancan con los de hoy): 1 ronda inicial y hasta **4 revisiones** (`MAX_REVISIONES`), hasta **2 rondas de QA visual**
  (`RN_QA_VISUAL_RONDAS`), un tiempo máximo y un tope de tokens por generación. Los «120 pasos» de Codex contaban comandos y ediciones; aquí no
  existen y se reemplazan por estos topes (**cambio de comportamiento**, anotado).
- **Cupo y sesión:** `ErrorIa::SinCupo { vuelve_en }` deja la generación en `espera_cupo` y avisa a Coordinación (como la spec 014); `SesionVencida`
  falla con aviso; **nunca** pasa a la clave de pago por su cuenta. Un corte con trabajo escrito se «rescata» como hoy: se revisa lo hecho y, si pasa,
  se entrega con aviso.
- **Modelos y rutas:** el diseñador usa la ruta `Texto`; el QA visual, la ruta `Analisis` (otro juez que el que diseñó); las fotos, `Imagen`. Qué
  modelo es cada uno son **datos de `ia_rutas`** (hoy el generador usa `gpt-6.1-sol` con esfuerzo medio y el agente de publicaciones `gpt-6.2-sol`; se
  cargan como datos y se cambian sin tocar código).
- **Pasos deterministas (no son herramientas del modelo):** validar el brief, preparar medios, escribir los datos del evento y el cuestionario, calcular
  secciones posibles, armar prompts y hojas, exportar, versionar, comparar con el molde y calcular el parecido.
- **Riesgo declarado:** Codex iteraba solo, mirando capturas dentro de una sesión; las rondas son más gruesas. Mitigación: cada ronda recibe todos los
  archivos y las capturas de la anterior; los topes son configurables; la prueba real con la suscripción (criterio 5 de la spec) lo mide antes de
  fusionar.
- **Seguridad del prompt:** el brief, las referencias de terceros y las respuestas del modelo son datos no confiables; el texto de una página de
  referencia nunca se pega como instrucción. Las URL de referencia pasan por la lista de bloqueo de red interna (SSRF) antes de abrirse.

## 6. Revisión: quién decide cada control
El navegador (pregunta 3) **mide**; Rust **decide** y arma el informe. La página a revisar la sirve el propio navegador desde los archivos que se le
mandan, con un «CRM falso» interno que captura los envíos (como `revisar/servidor.ts`); no se abre nada público.

| Grupo | Controles (id de `revisar.ts`) | Cómo |
|---|---|---|
| Sin navegador, sobre el HTML y el zip | `build` (la plantilla compila), `base` (todos los enlaces y recursos son relativos a la `base`), `kit`, `datos`, `relleno`, `secciones`, `peso`, `dominios`, `accesibilidad` (`alt`, un `h1`, `lang`), `ajustes`, `parecido`, `embudo` | `scraper` sobre cada página (pregunta 2) y cuentas propias |
| Con navegador, sobre la página abierta a 390×844 | `cta_visible`, `movil_scroll`, `consola`, `pixel_carga` (espía de `fbq`), `sin_js`, `embudo_secciones` (bajar y ver) | guion de sondeo |
| Con navegador, flujos | `registro_corto`, `cuestionario_calificado`, `cuestionario_no_calificado`, `crm` (llega una sola vez y quien no califica no llega), `pago`, `pasado` (con la hora cambiada) | guion con datos de prueba y respuestas capturadas |
| Con navegador, a 1440 px y visuales | `contraste` (axe, pregunta 4), imágenes repetidas, fotos recortadas o deformadas, texto cortado, casillas, `escritorio_scroll`, comparación con el molde | guion y capturas |

Cada control es una función pura de `generador-domain` (entrada: las medidas; salida: `Control { id, nombre, bloquea, ok, detalle }`), con su prueba
que lo hace fallar a propósito. Los **límites de peso** son constantes con nombre. La **calificación** del cuestionario que se usa al revisar es la
misma `calificar` de dominio que usa el receptor (una sola implementación).

## 7. Navegador, imágenes, zip y plantillas (según tus respuestas)
- **Plantillas (pregunta 1):** con `minijinja` cada componente del kit es una macro en `kit/`; el renderizador pasa el `ContextoDePagina`. Antes de la
  tarea se lee https://docs.rs/minijinja/3.1.0 (el plan no fija nombres de funciones).
- **Navegador (pregunta 3):** con la opción (a), una **spec aparte** amplía `render` con `POST /pagina/capturar` y `POST /pagina/sondear`; el
  generador lo llama por `plataforma::cliente_http` (a la que se le suma lo que falte, sección 13). Con (b) o (c), un puerto `Navegador` en
  `generador-application` y su adaptador en `generador-outbound`. En los dos casos, el servicio de pruebas es un **navegador falso** (devuelve
  medidas fijas) para las pruebas unitarias y de integración, y el real solo en E2E.
- **Imágenes y video (pregunta 5):** `image` para tamaño, recorte y mosaico; `ffmpeg` por `std::process::Command` con argumentos fijos (nunca un
  texto de una persona como argumento), tope de tiempo y de salida, para video y WebP. El servicio avisa si no está `ffmpeg`.
- **Zip (pregunta 5):** `zip` para escribir el paquete y para leer cada archivo al servirlo, con los límites de hoy (30 MB, 100 MB descomprimido, 500
  archivos, rutas `[A-Za-z0-9._@-]` separadas por `/`, sin `..`). Lo que se sirve se cachea en memoria con tope.
- **Archivos (decisión 4):** la landing se guarda con `archivos-api::GuardarArchivo`. Hoy `archivos` solo acepta `image/png`, `image/jpeg`, `image/webp` y
  `video/mp4`: **hace falta sumar `application/zip` y `text/html` y subir el tope de bytes** (una migración nueva de `archivos` y su lista `TipoMime`;
  una migración fusionada no se edita). Es un cambio en un módulo compartido: se avisa (sección 13). S3 o R2 después: lo decide el adaptador de
  `archivos`, no esta spec.
- **JS del kit (pregunta 6):** archivos planos en `generador-outbound/kit/js/`, con el mismo contrato de `CONTRATO-REGISTRO.md` ya unificado (sección 9).

## 8. Rutas
**Con sesión** (`/v1/empresas/{e}/…`, `exigir_sesion`, `Actor` y 404 para lo ajeno; los `GET` son consultas y el resto comandos). Errores: 422
`dato_invalido` (con `campo`), 409 `conflicto_version`, `campana_publicada`, `paso_fuera_de_orden`, `falta_para_publicar` (con `motivo`),
`aprobar_bloqueada` (con motivos) y `empresa_suspendida`; 404 `no_existe`; 403 `sin_permiso`; 401 `no_autenticado`; 503.

| Ruta | Permiso | Qué hace |
|---|---|---|
| `GET campanas?estado&marca_id&cuenta_id&buscar&cursor&limite` | `campanas:ver` | listado con avance (pasos hechos de 6) y acción pendiente |
| `GET campanas/{c}` · `POST campanas` · `PATCH campanas/{c}` | `ver` · `manejar` | ficha, crear y editar con `version` |
| `PUT campanas/{c}/landing` | `campanas:manejar` | titular, descripción, registro, planes, dirección, Pixel y etapas, cuestionario completo (preguntas, opciones con puntos y `descalifica`, puntaje mínimo, filtro) |
| `GET campanas/{c}/pasos` · `POST campanas/{c}/pasos/{paso}` | `ver` · `manejar` | los seis pasos y completar el que toca (4 y 5) |
| `POST campanas/{c}/prueba` | `campanas:manejar` | el enlace «Abrir la página para probar» con su marca (24 h) |
| `POST campanas/{c}/comprobaciones/{clave}` | `campanas:manejar` | «Ya lo vi en Meta» y volver a comprobar |
| `POST campanas/{c}/publicar` · `POST campanas/{c}/terminar` | `campanas:publicar` | publicar y terminar la campaña |
| `GET campanas/{c}/versiones` · `GET …/versiones/{n}` · `POST …/versiones` (multipart) | `ver` · `ver` · `manejar` | listar, ver y **subir** una página (HTML o zip) |
| `GET …/versiones/{n}/revision` · `POST …/versiones/{n}/revision` | `ver` · `manejar` | resultado y relanzar |
| `POST …/hallazgos/{h}/descartar` · `PUT …/mapeo` · `POST …/versiones/{n}/aprobar` | `manejar` | descartar con motivo, confirmar opción → fecha y aprobar |
| `GET …/versiones/{n}/html-final?formato=fragmento` | `campanas:ver` | la página montada de una subida (reproducible: mismo `sha256`) |
| `POST campanas/{c}/generaciones` | `landings:generar` | pedir la landing con IA (202; idempotente por clave) |
| `GET campanas/{c}/generaciones/{g}` · `POST …/cancelar` | `ver` · `generar` | avance por etapa, informe y cancelar |
| `POST campanas/{c}/generaciones/{g}/cambios` · `…/reintentar` | `landings:generar` | pedir cambios sobre la vigente y retomar |
| `GET campanas/{c}/generaciones/{g}/descargar` | `campanas:ver` | el zip |
| `PUT campanas/{c}/ajustes` · `GET …/ajustes` | `manejar` · `ver` | el editor visual (lista cerrada de propiedades) |
| `POST campanas/{c}/medios` · `POST …/fotos-ia` · `POST …/fotos-ia/{f}/aprobar` | `landings:generar` | subir medios, proponer una foto con IA y aprobarla una por una |
| `POST cuestionarios/proponer` · `GET cuestionarios/plantillas` | `landings:generar` · `ver` | cuestionario propuesto por IA y plantillas |
| `GET/PUT marcas/{m}/kit` · `…/ponentes` · `…/cifras` · `…/testimonios` | `marcas:ver` · `marcas:manejar` | datos de marca del kit |
| `GET anuncios/cuentas` · `POST anuncios/cuentas` · `PATCH anuncios/cuentas/{a}` | `anuncios:ver` · `anuncios:manejar` | cuentas (sin `secreto_ref`) |
| `GET anuncios/pixeles` · `PUT anuncios/pixeles/{p}` · `GET anuncios/pixeles/{p}/lecturas` | `ver` · `manejar` · `ver` | Pixeles y lecturas |

**Públicas, sin sesión** (en `campanas`, `captacion` y `webhooks`; se montan **fuera** de `exigir_sesion`, con `con_capas` de `plataforma` y
`con_cors` con los orígenes de `config`):

| Ruta | Qué hace |
|---|---|
| `GET /l/{codigo}/` y `/l/{codigo}/{*resto}`; `GET /l/{codigo}/v{n}/{*resto}`; el dominio propio con su ruta | sirve la versión aprobada o una versión concreta; caché larga solo para lo inmutable; el mismo 404 en todo fallo |
| `GET /l/{codigo}/medicion.js` | el guion de una página subida, con la configuración vigente y **sin** secretos |
| `POST /l/{codigo}/etapas` | recorrido: una etapa por `(visita, evento)`, sin datos de la persona; 204 |
| `POST /l/{codigo}/registro` | **receptor único** (sección 9); 202 con cuerpo fijo; 413, 422 y 429 |
| `GET /webhooks/meta` · `POST /webhooks/meta` | verificación de Meta y aviso firmado (sección 10) |

Las públicas no devuelven ids internos, nombres de empresa ni mensajes de la base; el cuerpo de un 404 y el de un 202 son siempre los mismos.

## 9. Receptor único de registro (`captacion`) y landing pública
**Contrato** (reemplaza `IntakeRequest` y `EnvioRegistro`; se parte del segundo, que ya lleva `registro_id`, parcial y final, idempotencia y
`event_ids`): `registro_id`, `pagina`, `version_cuestionario`, `paso`, `completo`, `respuestas` (`{clave: texto | lista | booleano}`), `utm`,
`fbclid`, `fbp`, `fbc`, `event_ids`, `consentimiento_version`, `marca_prueba?`, `enviado_en`. **Los dos guiones** (el motor del kit y el de una
página subida) mandan este mismo cuerpo; el guion de Systeme.io detecta nombre, teléfono, correo y sesión como hoy y arma las `respuestas`.
- **Orden fijo, lo barato primero:** tope de cuerpo (capa de `plataforma`) → semáforo de pedidos a la vez → campo trampa (si viene lleno: 202 sin
  crear nada) → ubicar la campaña por `codigo` (`landings_publicas`; sin ella, el mismo 404) → fijar la empresa → validar → tope por campaña y
  ventana (`topes_de_registro`, con `Retry-After`) → ¿marca de prueba válida? → idempotencia `(registro_id, completo)`.
- **Validar y recalcular:** carga el cuestionario de `version_cuestionario`; valida cada respuesta con las reglas de hoy (obligatorias, correo, WhatsApp de 9
  dígitos, opciones que existen, palabra de confirmación sin tildes ni mayúsculas); **calcula `calificado` y `puntaje` con `calificar`** (ninguna opción que
  descalifique y puntaje ≥ mínimo; sin filtro, todo registro completo califica) e **ignora** lo que diga el navegador; si difiere, lo anota en
  `registros_recibidos`.
- **Completo, no de prueba:** `RegistrarDesdeLanding` con `id_externo = registro_id`, la marca y el producto de la campaña y el origen (`utm_*`, `fbclid`,
  `fbp`, `fbc`; `ctwa_clid` si llega); el consentimiento sale de `textos_consentimiento` y la IP de la conexión (detrás del proxy, de la cabecera que
  diga `config`, nunca del cuerpo). Después, si la campaña tiene `fecha_evento_id` (por la respuesta de tipo `sesion` o la única fecha), la
  inscripción de eventos. Después, `atribuciones` y la cola de conversiones (R33). Por último, si el lead es nuevo y calificó, `EncolarPlantilla`
  (pregunta 13). Cada paso es idempotente: si uno falla, el reintento con el mismo `registro_id` continúa desde donde quedó y no duplica.
- **Parcial (paso 1):** va a los interesados de seguimiento (su API, por acordar); no crea lead ni oportunidad; sale una sola vez por registro.
- **Prueba:** si la `marca_prueba` es vigente y de esa campaña, solo se escribe `pruebas_recibidas` y se responde como éxito; el Pixel de la página
  tampoco manda `Lead` ni «Se registró» en una prueba (lo hace el guion de medición).
- **Respuesta fija:** 202 con el mismo cuerpo exista o no la persona; los errores de seguimiento se traducen sin revelar nada.
- **Qué NO hace:** no usa cookies de sesión, no identifica por IP salvo para el consentimiento, y no registra teléfonos ni nombres en trazas.
- **Números iniciales** (por configuración; pregunta 11): cuerpo 16 KB, 5 pedidos a la vez por campaña, 60 registros por minuto por campaña.
- **Etapas** (`POST /l/{codigo}/etapas`): mismo orden fijo, sin el paso de validación personal; cuerpo de texto plano o JSON con `visita`, `evento`,
  `disparador`, UTM y `v`; tope propio por visita.

## 10. Meta, simulado en local: webhooks, Lead Ads y Conversions API
Todo lo que llega o sale hacia Meta se prueba contra un **servicio falso** (`servicios_falsos`, como hizo la spec 012). Las URL base de la Graph API y de
la Conversions API vienen de `config`, así que el servicio real y el falso solo difieren en ese valor. **Antes de cada tarea se lee la referencia oficial
de Meta** (webhooks, Lead Ads Retrieval, Conversions API, estadísticas de Pixel); el plan no fija rutas ni campos de Meta que no se hayan visto.
1. **Verificación (`GET`):** compara `hub.verify_token` con `config::meta_verify_token` en tiempo constante y responde el `hub.challenge` solo si es un
   entero corto (no refleja texto de quien ataca).
2. **Firma (`POST`):** cuerpo **crudo** (`Bytes`, con tope), HMAC-SHA-256 con el App Secret y comparación con `Mac::verify_slice` de `digest` 0.11.3
   (tiempo constante; https://docs.rs/hmac/0.13.0, fuente en `~/.cargo/registry/src/*/digest-0.11.3/src/mac.rs`). La cabecera debe ser `sha256=` más 64
   hexadecimales (se decodifican con `hex`); todo lo demás es 401 sin tocar la base. Nada de criptografía a mano; el secreto y la firma no van a trazas.
3. **Guardar una sola vez:** el cuerpo se parte en avisos; cada uno recibe su `id_externo` (el `leadgen_id`, o un hash del contenido si no trae uno) y se
   inserta con `ON CONFLICT (proveedor, id_externo) DO NOTHING`; repetido = 200 sin reprocesar. Una transacción corta (ARCH-06) y sin llamar a Meta con ella abierta.
4. **Ubicar la empresa:** por `anuncios.cuentas_externas` (el `page_id`); sin empresa, el aviso termina en `sin_empresa`.
5. **Procesar fuera del pedido:** un trabajador supervisado, acotado con semáforo, cancelable y con apagado ordenado (ARCH-07) toma los pendientes con
   `FOR UPDATE SKIP LOCKED` y llama a quien registró el proveedor (`webhooks-api::ProcesadorDeAvisos`). `captacion` registra el de `leadgen`; **chats
   registra el suyo para los mensajes de WhatsApp** (su origen `(c:código)` y `ctwa_clid` no se tocan aquí). Éxito = `procesado_en`; fallo = `error` corto
   sin datos personales, `intentos + 1` y espera creciente hasta un tope; empresa suspendida = `empresa_suspendida` sin reintento.
6. **Lead Ads:** el procesador toma `leadgen_id` y `form_id`; busca la campaña por `(empresa, form_id)` (`campana_formularios_meta`); pide los datos a la
   Graph API simulada con el token de la integración (`secreto_ref`, leído por `anuncios-api`) usando `plataforma::cliente_http`, a la que se le suma
   `get_json` con el mismo tiempo máximo, tope a la vez y tope de bytes; y entrega a seguimiento con origen `formulario_meta` (la vía en
   `RegistroLanding` se acuerda con la otra sesión). Sin campaña: «sin atribuir».
7. **Conversions API (cola):** la escribe el receptor en `anuncios.conversiones_meta` en la misma transacción que la atribución (el `event_id` es el del
   Pixel del navegador; si el navegador no lo mandó, se genera uno). El trabajador toma `pendiente` con `SKIP LOCKED`, arma el cuerpo (contacto en
   hash SHA-256 con `sha2`, normalizado como pide Meta; `fbp`, `fbc`, IP y agente de usuario), llama al servicio simulado y marca `enviada`; con error
   reintenta con espera creciente y tope, y luego `fallida`. Al enviar, el cuerpo se vacía; los `fallida` y `enviada` se purgan a los 90 días.
8. **Lectura del Pixel:** un trabajo periódico (patrón de `TareaLecturaMeta`) pide a la Graph API simulada los conteos por hora de cada Pixel de
   landings publicadas (los 7 días que Meta permite la primera vez, y después desde la última hora leída menos tres) y los guarda en
   `pixel_conteos`; un solo lector por Pixel (`leyendo_hasta`) y no relee uno leído hace menos de 60 s.
9. **Purga:** la hace el mismo trabajador: avisos procesados a los 90 días, etapas y pruebas a los 180 y conteos viejos de `topes_de_registro` (los
   números los confirma el dueño: pregunta 23).

## 11. Lo que se consume y lo que se pide a otras sesiones
| API | De quién | Estado | Qué pasa mientras |
|---|---|---|---|
| `seguimiento_api::RegistrarDesdeLanding` (contrato de la spec) | seguimiento | acordada, por llegar a `main` | doble de prueba con la misma firma |
| La **vía** del lead (`landing` o `formulario_meta`) en `RegistroLanding`, o una operación hermana | seguimiento | **por pedir** | Lead Ads usa el doble |
| El tipo de `respuestas` y cómo se guarda una opción múltiple en `lead_respuestas` | seguimiento | **por acordar** | se asume `Vec<(PreguntaId, String)>` |
| `PreguntaId` (y `CampanaId`) en `kernel` con `id!` | kernel (compartido) | **por pedir** | se avisa antes de tocar |
| Interesados (registro parcial) | seguimiento | **por pedir** | el parcial se guarda solo en `registros_recibidos` |
| `conversaciones_api::EncolarPlantilla` | chats | acordada | doble de prueba |
| Inscripción de eventos y `REGISTRO_CERRADO` | agente principal (spec 020) | **por acordar** la firma | doble de prueba |
| Una consulta de eventos para el embudo (inscritos, confirmados, asistentes por lote de contactos) | agente principal | **por pedir** | el embudo muestra registros y etapas, sin lo de eventos |
| `campanas_api::{nombres, ConsultaCampanas, RegistrarAtribucion, ValidarPrueba}` | **esta spec** | se ofrece | — |
| `archivos`: tipos `application/zip` y `text/html`, tope de bytes | archivos | **por pedir** | sin ello no se puede guardar la landing |
| `render`: `POST /pagina/capturar` y `/pagina/sondear` | spec aparte de `render` | si la pregunta 3 es (a) | navegador falso |
| `ia`: ninguna API nueva (cola propia, pregunta 17) | ia | — | — |

## 12. Permisos (al final de `kernel::Permiso`; migración 0013 de `usuarios`, reservada)
Después del último fusionado de cada rama (hoy `seguimiento:ver_todo`; chats y la spec 020 traen los suyos): se avisa a la sesión «crm backend»
y se escribe tras el último que esté en `main` al abrir T0. Con la recomendada de la pregunta 14:

| Código | Descripción | Roles base |
|---|---|---|
| `campanas:ver` | Ver las campañas, sus landings, pasos y revisiones | Gerencia, Marketing, Coordinación, Administrador |
| `campanas:manejar` | Crear y editar campañas, landings, cuestionarios y pasos; subir y aprobar páginas | Coordinación, Administrador |
| `campanas:publicar` | Publicar y terminar campañas | Coordinación, Administrador |
| `landings:generar` | Pedir, cambiar y cancelar landings con IA (gasta el cupo del plan) | Coordinación, Administrador |
| `anuncios:ver` | Ver las cuentas que anuncian, los Pixeles y su estado | Gerencia, Coordinación, Administrador |
| `anuncios:manejar` | Registrar y cambiar cuentas que anuncian y Pixeles | Administrador |

Se suman al catálogo de `usuarios.permisos` (una prueba lo compara con el enum, A42) y a los roles base de las empresas que ya existen. Las rutas
públicas y los webhooks **no usan permisos**: se protegen por firma, tope, marca de prueba y 404 uniforme.

## 13. Coordinación y archivos compartidos (se avisa antes de tocar)
`Cargo.toml` y `Cargo.lock` (cinco módulos, `hmac`, `sha2` y `hex` directos, y los crates que apruebes), `shared/kernel` (ids y permisos), `platform`
(`config`: App Secret, verify token, URL base de la Graph API y de la Conversions API, orígenes de las landings, IP del proxy, topes; `cliente_http`:
`get_json`), `apps/api` (composición, trabajadores, rutas públicas fuera de `exigir_sesion`, servicios falsos), `architecture-tests` (`MODULOS_CQRS`,
ciclos y la lista de crates de infraestructura con los nuevos), `docs/api/openapi.json`, `scripts/e2e.sh`, `deploy/local/compose.yaml` (`render`
ampliado y `ffmpeg` si hace falta) y `AGENTS.md` (tabla «Piezas que ya existen»). Piezas de otras sesiones: la API de seguimiento y sus claves
foráneas, `contactos`, chats, eventos y ventas (spec 020), `archivos` (tipos) y `render`. **No se toca ninguna tabla ajena.**

## 14. Auditoría (acción · entidad · `entidad_id`)
| Comando | Cambios guardados |
|---|---|
| `crear` · `campana` · `editar` · `campana` | marca, producto, cuenta, estado; campos cambiados (nunca la frase ni el texto de la landing completos: solo cuáles) |
| `editar_landing` · `campana` | modo de registro, cantidad de preguntas, versión del cuestionario |
| `completar_paso` · `campana` | el paso; `aprobar` con la versión; `comprobar` con la clave |
| `publicar` · `terminar` · `campana` | estado antes y después |
| `subir_version` · `aprobar_version` · `descartar_hallazgo` · `campana` | número, huella, tipo; motivo del descarte |
| `pedir_generacion` · `cancelar_generacion` · `aprobar_foto_ia` | campaña y número; quién aprobó |
| `registrar` · `cambiar_estado` · `cuenta_anuncios` | plataforma y estado; **nunca** `secreto_ref` |
Lo que llega por la landing o Meta deja la auditoría de seguimiento (actor `sistema`); `webhooks_recibidos` y `registros_recibidos` son sus propios registros.
La marca de prueba inválida deja `registro_con_marca_invalida`. No se guardan nombres, teléfonos, textos de formularios ni tokens.

## 15. Pruebas (los cinco tipos, `arquitectura.md` §7)
- **Unitarias:** dominio (estado de la campaña, orden de los pasos, qué falta para publicar, código, cuestionario con descalificación y puntos, `calificar` con
  los casos de `cuestionario.ts`, normalización del teléfono, detectores de fechas, formulario, campos y día de campaña, cada control de la revisión, embudo
  y disparadores, ajustes de CSS, rutas permitidas del arnés, firma bien y mal formada) y casos de uso con **dobles de los puertos** (modelo falso, navegador
  falso, seguimiento, eventos y chats falsos; permisos, `version`, suspendida, tope de pedidos, procesador con Meta caído).
- **Integración** (PostgreSQL 18): RLS de cada tabla, rota a propósito; `GRANT` (42501); índices globales con solo identificadores; idempotencia de avisos y de
  registros con pedidos a la vez; orden de los pasos con dos pedidos a la vez (`SELECT … FOR UPDATE` de la landing); transacción única de la cola de
  conversiones con la atribución; purga; zip en `archivos` y vuelta a leerlo; un archivo que no es un tipo permitido.
- **Aceptación:** `// Aceptación: 024-A#` en cada escenario de la spec.
- **E2E:** sección «Landing de punta a punta» de `scripts/e2e.sh` con el servicio real, Keycloak y PostgreSQL reales, y los servicios falsos locales (Meta, modelo
  de texto, puente de imágenes, navegador/`render`): crear una campaña y su cuestionario → **generar** → **revisar** → completar los **seis pasos** con la marca
  de prueba → publicar → registrarse por la landing (calificado y no calificado) → comprobar que el lead **llegó a seguimiento** con su campaña y que la
  Conversions API falsa recibió el evento con los mismos `event_ids`; un aviso `leadgen` firmado (y otro con firma mala). Sin red externa ni secretos reales.
- **Seguridad** (demostradas fallando: se rompe, se mira que falle y se restaura): firma ausente, ajena y con un byte cambiado; verify token malo; 404 uniforme;
  entradas hostiles; zip con `..` y que se infla; SSRF en una URL de referencia; empresa suspendida; ids de otra empresa; datos personales y secretos fuera de
  las trazas y de `registros_recibidos`; `cargo audit` y `cargo deny` con los crates nuevos.
- `apps/api/tests/sentencias.rs` mide cada ruta nueva; los `GET` no escriben; el `POST` público tiene su tope (el número del registro completo se acuerda con la
  sesión «crm backend», porque lo hace seguimiento).

## 16. Orden y bloques (pregunta 9)
Depende de la fase 5 en `main`. Cada bloque se aprueba y se prueba solo; hasta 3 implementadores a la vez, con `pesado.sh`.
- **B1 Campañas y registro:** `anuncios` (cuentas y Pixeles), `campanas` (campañas, landing, cuestionario, pasos, marca de prueba, versiones, servir, medición y
  etapas, atribución), `captacion` (receptor único y tope). Con una página subida a mano y un navegador falso.
- **B2 Generador núcleo:** datos de marca, kit en plantillas, medios, arnés de diseño, revisión y empaquetado en `archivos`. Con el modelo falso.
- **B3 Meta simulado:** `webhooks`, Lead Ads, Conversions API y lectura del Pixel.
- **B4 Lo grande del generador:** QA visual, referencias y molde, fotos con IA, ajustes del editor y cuestionario propuesto por IA.
- **B5 Subida de Systeme.io:** detectores, revisión con IA, montaje con `lol_html`, mapeo y HTML final.
- **Cierre:** E2E completo, registros, PR.

## 17. Crates: lo ya aprobado
- **Ya aprobados antes:** `hmac` 0.13.0, `sha2` 0.11.3 y `hex` 0.4.3 (ya en `Cargo.lock`; pasan a dependencia directa).
- **Aprobados por el dueño el 2026-12-16** (versión leída con `cargo info` ese día; se vuelve a comprobar al agregarlos a `Cargo.toml`, que solo lo
  hace T0 y fija la versión exacta con `=`):

| Crate | Versión | Licencia | Para qué | Pregunta |
|---|---|---|---|---|
| `minijinja` | 3.1.0 | Apache-2.0 | plantillas del kit y de las páginas de la IA | 1 |
| `scraper` | 0.29.0 | ISC | leer HTML (revisión, detectores) | 2 |
| `lol_html` | 3.0.3 | BSD-3-Clause | montar una página subida sin reserializar | 2 |
| `image` | 0.25.10 | MIT o Apache-2.0 | tamaño, recorte, bordes con transparencia y mosaico | 5 |
| `zip` | 9.9.0 | MIT | leer, validar y escribir el paquete de la landing | 5 |

- **Herramientas aprobadas que no son crates:** `ffmpeg` del sistema (videos y WebP, con `std::process::Command`); `axe-core` 4.14.1 (MPL-2.0) dentro de `render`; y la
  **ampliación de `render`** con `POST /pagina/capturar` y `POST /pagina/sondear` en una **spec aparte**.
- **Descartados:** `askama`, `tera`, `chromiumoxide`, `headless_chrome` y `fast_image_resize` (no entran). Al elegir `render` como navegador, no hay puerto `Navegador`
  con adaptador propio: el generador llama a `render` por `plataforma::cliente_http`.
- **No hacen falta:** otra librería de límites (la pregunta 11 es sin crates), `schemars` directo, un ORM, un cliente HTTP nuevo, un cliente de modelos, ni una
  implementación de OIDC o de criptografía a mano.
- Cada crate nuevo exige leer su documentación en la versión fijada antes de usarlo (`no-inventar.md`) y pasar `cargo audit` y `cargo deny` (la licencia de
  cada uno debe estar en `deny.toml`; si falta, T0 lo pide).
