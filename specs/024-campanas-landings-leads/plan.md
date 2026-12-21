# 024 · Plan técnico: migración a Rust de campañas, landings y generador

**Estado:** aprobado por el dueño el 2026-12-16, **incluida la §4 rehecha por la regla de tablas** (ya no se crean más tablas que las del diseño) y sus cinco excepciones, que el dueño ya contestó
(X1, X3 y X4 sin tabla; X2 con **una** tabla, `landing_hallazgos`; X5 con política de lectura solo sobre `campanas`; el `page_id` lo resuelve chats). La pregunta 30 (registro parcial) también quedó contestada: **(b)**, se guarda ya como lead (sección 9). El código espera a la fase 5 en `main`. Mandan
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
| Astro build (rutas, `base`, optimización de imágenes, Tailwind 4, nombres con hash) | Un **renderizador propio**: recorre las páginas, pone la `base`, copia los recursos con nombre por contenido (SHA-256) y deja CSS plano (el diseño de la IA es CSS propio; **sin Tailwind solo si la página se ve igual**: la prueba de paridad de R40 lo decide) | `generador-application::exportar` | Parcial: SHA-256 con `sha2` sí; plantillas y zip, preguntas 1 y 5 |
| JS de navegador del kit (motor del cuestionario, Pixel y etapas, cuenta regresiva, `.ics`, fachada de video, calificar) | **Archivos `.js` planos** copiados al kit; no es Rust | `generador-outbound/kit/js/` | **No:** **pregunta 6** |
| Agente de diseño (Codex SDK, `gpt-6.1-sol`, sandbox, 120 pasos, skill `impeccable`) | **Arnés por rondas** sobre `ServicioIa::texto` (`Tarea::Texto`): el modelo devuelve archivos; el código valida, guarda y revisa (sección 5) | `generador-application::disenar` | Sí (`ia-api`); la skill, **pregunta 7** |
| `permisos.ts` y `guardia.ts` (qué puede escribir el agente; deshacer lo prohibido) | Lista de rutas permitidas **antes** de guardar; no hay disco ni comandos que deshacer | `generador-domain::RutasPermitidas` | Sí |
| `prompt-sistema.md` (250 líneas), `PRODUCT.md`, `DESIGN.md`, `KIT.md` | Prompts versionados como texto, `include_str!` como en publicaciones | `generador-outbound/prompts/` | Sí |
| Cola y panel Fastify (`cola.ts`, `estado.ts`, `/api/trabajos/:id`) | `ia_trabajos` (con `campana_id`) y trabajador supervisado (patrón de `notificaciones-inbound` y `trabajador_publicaciones.rs`) | `generador-inbound`, `apps/api` | Sí (§4.3: cambio en `ia`) |
| Medios: `sharp` (WebP 2000 px, sin EXIF) y `ffmpeg` (720 p, póster) | `image` + `ffmpeg` del sistema | `generador-outbound::medios` | **No:** **pregunta 5** |
| Hoja de contactos de fotos para el modelo | Mosaico en una sola imagen que se manda como `ImagenEntrada` | `generador-outbound::hoja` | Pregunta 5 |
| Referencias: capturas con Playwright, ficha del molde, animaciones | Capturas y sondeo por el **navegador**; la ficha y el resumen se arman en Rust | `generador-outbound::referencias` | **No:** navegador, **pregunta 3** |
| Fuentes del molde (Google Fonts) | `cliente_http` con lista de dominios permitidos | `generador-outbound::fuentes` | Sí |
| Fotos del ponente al estilo del molde (Codex `image_gen`) | `ServicioIa::imagen` (puente `chatgpt`), con referencias de identidad y composición | `generador-application::fotos_molde` | Sí (spec 012) |
| Revisión (Playwright + `axe-core`): 20 controles | Cada control es una función de dominio que decide con datos; las medidas las toma el navegador (sección 6) | `generador-application::revisar` | **No:** **preguntas 3 y 4** |
| QA visual con IA | `ServicioIa::texto` con `Tarea::Analisis` y capturas como `ImagenEntrada`; salida con esquema | `generador-application::qa_visual` | Sí |
| Comparación con el molde y `parecido` (distinto del último evento) | Cuentas simples en Rust (fuente, paleta, secciones; huella del `tema.css` contra la última landing de la marca) | `generador-domain` | Parcial: montaje con `image` (pregunta 5) |
| Exportar zip con Pixel real y `base` | Zip en memoria y guardado en `archivos` | `generador-outbound::zip` | **No:** `zip`, **pregunta 5** |
| Versiones (`versiones.ts`) | `landings.archivo_id` y `archivo_aprobado_id` (X1: sin tabla) | `campanas` | Sí |
| Editor visual (`ajustes.json`, reglas CSS cerradas) | `landings.ajustes` y el mismo generador de CSS, con la misma lista de propiedades y filtro de valores | `generador-domain::ajustes` | Sí |
| Cuestionario propuesto por IA (`panel/src/ia.ts`) | `ServicioIa::texto` con esquema del cuestionario | `generador-application::cuestionario_ia` | Sí |
| Panel y puente con el CRM (`GeneradorLandingsHttp`) | **Desaparecen:** el generador es un módulo del mismo servicio; la pantalla la hace el frontend | — | Sí |
| `basic_auth` compartido del panel | OIDC y permisos por empresa | `identidad`, `kernel::Permiso` | Sí |

Del lado CRM (Java):

| Pieza de hoy | En Rust | Dónde |
|---|---|---|
| `campana`, `campana_variante`, `campana_version` | `campanas`, `landings` (una por campaña; la vigente y la aprobada) | `campanas` |
| `campana_revision`, `campana_hallazgo`, detectores, `RevisorIa` | `landings.revision_*` y `landing_hallazgos`; detectores de dominio puros; juez con `ServicioIa` | `campanas-domain`, `campanas-application` |
| `MontadorLanding`, `GuionRegistro` | Montaje con `lol_html` (pregunta 2) y el guion único de registro (JS plano) | `campanas-outbound` |
| `PasosDeLanding`, `campana_paso`, `campana_marca_prueba`, `campana_prueba_recibida` | `landing_pasos` y las columnas de comprobación de `landings`; la marca de prueba es una marca firmada | `campanas` |
| `campana_etapa`, `campana_medicion`, `campana_publicada`, `GuionMedicion` | `landings.prefijo_eventos` y `etapas`, `cuentas_anuncios.pixel_recurso_id`; `medicion.js`; sin recorrido propio (X4: basta el Pixel) | `campanas` |
| `LecturasMeta`, `meta_pixel_conteo`, `meta_pixel_lectura` | `pixel_conteos` y el cerrojo en `recursos`, con la lectura periódica y manual contra la Graph API **simulada** (§10, punto 8) | `anuncios` |
| `campana_atribucion`, `EmbudoCampanas` | Se calcula desde `leads` (por la API de seguimiento) y las inscripciones | `campanas` |
| `POST /api/intake` y `registro.ts` (Systeme.io) | **Un solo** `POST /l/{codigo}/registro` | `captacion` |
| `Sitios.java`, `LandingPublicaController`, `AlmacenLandings` | Servir desde el zip de `archivos`, con caché | `campanas-inbound` |

## 3. Módulos y crates (pregunta 20: los cinco)
Cada uno con la forma de `contactos` y `seguimiento`; el que no tiene consultas propias omite `inbound` o `api`.

| Módulo (esquema) | Responsabilidad | Depende de (solo por su `api`) |
|---|---|---|
| `anuncios` (`anuncios`) | cuentas que anuncian, integraciones, **la biblioteca de `recursos`** (Pixels, ponentes, fotos, testimonios, cifras y textos de marca: es la hoja de la que depende todo lo demás, así que no hay ciclos), **el historial por hora del Pixel (`pixel_conteos`) y su lectura periódica** y el envío a la Conversions API | `empresas-api`, `archivos-api`, `webhooks-api` (registra el procesador de Lead Ads en `captacion`, no aquí) |
| `campanas` (`campanas`) | campañas, landing, cuestionario, pasos y comprobaciones, página vigente y aprobada, revisión y hallazgos, subida y montaje, medición, embudo, servir `/l/…` | `empresas-api` (marca), `anuncios-api` (cuenta conectada y Pixel), `archivos-api`, `ia-api` (juez), `ventas-api` y `eventos-api` (producto y fechas) |
| `generador` (`generador`; solo su auditoría) | datos de marca del kit (por `anuncios-api`), medios, referencias, diseño con IA, revisión con navegador, QA visual, fotos con IA, empaquetado, ajustes del editor y generaciones (`ia_trabajos`) | `campanas-api` (publicar una versión), `anuncios-api` (recursos), `ia-api`, `archivos-api`, `empresas-api` |
| `webhooks` (`webhooks`) | receptor común de proveedores y cola de salida: verificar, guardar una vez, despachar, enviar, purgar (`webhooks_recibidos`, `eventos_salida`) | `kernel`, `plataforma` |
| `captacion` (sin esquema) | receptor único de registro, tope de pedidos (en memoria), procesador de Lead Ads y cola de la Conversions API (escribe en `eventos_salida` por `webhooks-api`) | `campanas-api`, `anuncios-api`, `seguimiento-api`, `eventos-api`, `conversaciones-api`, `webhooks-api` |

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

## 4. Base de datos (regla del dueño, 2026-12-16: mandan las tablas del diseño; no se crean más)
**Regla:** mandan `docs/bd/modelo.txt` y `bd.sql`: todo conectado, sin huecos y bien normalizado, y **ya no se crean más tablas** que las del
diseño. Esta sección reemplaza la anterior, que sumaba 34 tablas. Cada dato nuevo vive en una tabla y columna **del diseño**, se **calcula**, sale
de **otra fase**, o es la **única excepción aprobada** (`landing_hallazgos`, 4.5). Un `jsonb` se usa solo para algo que se
lee y se escribe entero (un informe, las etapas de una landing, los ajustes del editor), nunca para esconder una relación ni una lista que se consulta
o se actualiza por partes. Las definiciones exactas se leyeron en `bd.sql` (líneas en la spec).

### 4.1 Qué tablas crea la 024
| Módulo (esquema) | Tablas del diseño que crea | Fuera del diseño (aprobada) | Auditoría |
|---|---|---|---|
| `anuncios` | `integraciones` (`bd.sql:112`), `cuentas_anuncios` (`:128`) y **`recursos`** (`:561`, la biblioteca de fotos, logos y textos; nadie la ha creado todavía) | **`pixel_conteos`** (4.3) | `anuncios.auditoria` |
| `campanas` | `campanas` (`:430`), `landings` (`:449`), `landing_pasos` (`:458`) y `formulario_preguntas` (`:466`) | **`landing_hallazgos`** (4.3) | `campanas.auditoria` |
| `webhooks` | `webhooks_recibidos` (`:829`) y `eventos_salida` (`:841`, la cola de salida; la fase 5 puede necesitarla: la crea quien llegue primero) | — | — (cada tabla es su propio registro) |
| `generador` | **ninguna** (usa `recursos` por `anuncios-api`) | — | `generador.auditoria` |
| `captacion` | **ninguna** (no tiene esquema ni migraciones; sus crates sí) | — | — |

**La cuenta final de la 024: 14 tablas = 9 del diseño + 2 fuera del diseño (`landing_hallazgos` y `pixel_conteos`) + 3 de auditoría.** Ya existen y **no se tocan** (solo se usan por su API): `leads`, `lead_respuestas`,
`consentimientos`, `oportunidades` (seguimiento y contactos), `archivos`, `ia_ejecuciones` e `ia_llamadas` (`ia`), `canales` (chats), `productos`, `fechas_evento` y `eventos` (fase 5). `ia_trabajos`
(del módulo `ia`, que es del dueño) recibe `campana_id`, y `publicacion_id` admite nulo, en la T0 de esta spec (4.3).
(20/12/2026: `integraciones` pasó a ser solo la del módulo de la spec 023, `integraciones.integraciones`; la 024 la usa por `integraciones-api` y crea 13 tablas, 8 del diseño.)

### 4.2 Cómo se conectan (todo con clave foránea real)
- `campanas.producto_id`, `fecha_evento_id` → `ventas.productos` y `eventos.fechas_evento` (compuesta con `empresa_id`); `cuenta_anuncios_id` →
  `cuentas_anuncios`; `creado_por` → **`usuarios.usuarios (id)`** (el diseño dice `membresias`; se sigue la convención del proyecto: quien actúa es un usuario).
- `landings (empresa_id, campana_id)` → `campanas`; `landings.archivo_id` y `archivo_aprobado_id` → `archivos`; `landings.meta_visto_por` → `usuarios.usuarios`.
- `landing_pasos (empresa_id, campana_id)` → `landings`; `completado_por` → `usuarios.usuarios`.
- `formulario_preguntas (empresa_id, campana_id)` → `landings`; `lead_respuestas.pregunta_id` → `formulario_preguntas` (ya está en el diseño).
- `cuentas_anuncios.integracion_id` → `integraciones`; `integraciones.conectada_por` → `usuarios.membresias` (módulo `integraciones`); `canales.integracion_id` y `cuenta_anuncios_id`
  (de chats) se enlazan con una migración de chats cuando existan estas tablas (spec 026, D-«pieza de Meta»).
- **El Pixel vive en un solo lugar: `recursos` tipo `pixel_meta`.** `cuentas_anuncios.pixel_recurso_id` (el por defecto de la cuenta), `landings.pixel_recurso_id` (el elegido por la landing) y `pixel_conteos.pixel_recurso_id` son claves foráneas compuestas `(empresa_id, …)` a `recursos (empresa_id, id)`; el `id` de Meta es `recursos.texto`.
- `recursos.marca_id` → `marcas`; `recursos.archivo_id` → `archivos`; `recursos.padre_id` → `recursos` (la foto de un ponente apunta a su ponente).
- `ia_trabajos.campana_id` → `campanas`; `landing_hallazgos (empresa_id, campana_id)` → `landings`, `archivo_id` → `archivos` y `descartado_por` → `usuarios.usuarios (id)`. `eventos_salida.entidad_id` es el id de un `leads` (sin clave foránea: el diseño lo deja genérico por `tipo`).
- Leads, contactos, consentimientos y oportunidades los escribe **seguimiento** por `RegistrarDesdeLanding`; la campaña llega en `leads.campana_id`.

### 4.3 Columnas nuevas en tablas del diseño (solo las necesarias, cada una con su porqué)
| Tabla | Columna | Por qué |
|---|---|---|
| `campanas` | `version integer NOT NULL` | editar sin pisar (arquitectura §7: se compite por versión) |
| `campanas` | `plantilla_confirmacion text` | la confirmación por WhatsApp de la pregunta 13 (aprobada) |
| `campanas` | `CHECK` del `codigo` (`^[0-9a-hjkmnp-tv-z]{8}$`), de fechas y de `frase` | validar en la base (no es columna) |
| `cuentas_anuncios` | `pixel_recurso_id uuid` (FK a `recursos`) | el **Pixel por defecto** de la cuenta (su `recurso` `pixel_meta`), que usan el kit y la Conversions API |
| `landings` | `origen text (generador o subida)` | los pasos y la revisión cambian según venga la página; no se puede deducir con certeza del archivo |
| `landings` | `archivo_id`, `archivo_aprobado_id` (FK a `archivos`) | la página en edición y la última aprobada (zip o HTML): reemplazan las versiones numeradas (excepción X1, resuelta sin tabla) |
| `landings` | `dominio_url`, `ruta_url` (par único) y `direccion` | el link propio (dominio con ruta) y la dirección de una página en otra web (paso 4) |
| `landings` | `prefijo_eventos text` y `etapas jsonb` (hasta 7, se leen y escriben enteras) | la medición: nombre de los eventos y etapas del embudo (hoy `campana_medicion`) |
| `landings` | `filtro boolean` y `puntaje_minimo smallint` | las reglas de calificación del cuestionario |
| `landings` | `consentimiento jsonb` (`{version, texto, cubre: [{finalidad, canal}]}`) | qué cubre la casilla, con los tipos de `kernel` (`FinalidadConsentimiento` y `CanalConsentimiento`); la 024 solo admite `promociones` o `recordatorios` por `whatsapp` o `email`; versión de 1 a 40 caracteres, texto de 1 a 2 000 y al menos una cobertura (los límites de la firma de seguimiento); sin ella no se publica |
| `landings` | `revision_estado text` (`en_curso`, `sin_hallazgos`, `con_hallazgos`, `no_disponible`), `revision_huella text`, `revisada_en timestamptz` | la revisión vigente de la página vigente es **un solo dato por landing**: su estado, la huella de los datos del evento y del cuestionario contra los que se hizo (si cambian, está vieja) y cuándo; los hallazgos van en `landing_hallazgos` |
| `landings` | `abrio_en`, `meta_visto_en`, `meta_visto_por` (nulo = lo marcó el CRM al leer a Meta) y `prueba_en` | las tres comprobaciones del paso 6 (reemplazan `landing_comprobaciones`) |
| `landings` | `pixel_recurso_id uuid` (FK a `recursos`; nulo = el de la cuenta) | el Pixel que usa esta landing, **elegido entre los Pixels de la marca** (hoy un evento elige uno de los de `marca.pixels`); el servidor comprueba que el recurso sea de tipo `pixel_meta`, de esa empresa y marca |
| `landings` | `ajustes jsonb` | los ajustes del editor visual: se leen y se escriben enteros |
| `landings` | `link_pago text` | el checkout de la única entrada de la landing (excepción X3, resuelta sin tabla) |
| `formulario_preguntas` | `paso smallint` | en qué paso del cuestionario va cada pregunta |
| `formulario_preguntas` | `ayuda text`, `palabra text` | ayuda de la pregunta y palabra exacta de `palabra_clave` (`CHECK`: solo ese tipo la lleva) |
| `formulario_preguntas` | `opciones jsonb` | las opciones con `texto`, `descalifica` y `puntos`: se escriben junto con la pregunta y no se consultan por separado (`CHECK`: solo `opcion_unica` y `opcion_multiple`, con 2 o más) |
| `formulario_preguntas` | `tipo` (valores) | **[CAMBIO]** el `CHECK` pasa de `texto, opcion, numero` a los diez tipos del cuestionario de hoy; nadie usa aún los tres anteriores |
| `formulario_preguntas` | `retirada_en timestamptz` y el `UNIQUE (empresa_id, campana_id, orden)` del diseño pasa a **índice único parcial** (`WHERE retirada_en IS NULL`) | desde que la campaña se publica por primera vez, toda edición de una pregunta la **retira** y crea otra fila (4.8); la retirada deja libre su `orden` **[CAMBIO]** |
| `recursos` | `tipo` (valores) | **[CAMBIO]** el `CHECK` suma `ponente`, `testimonio`, `cifra`, `video`, `referencia` y `pixel_meta` a `foto`, `logo` y `texto`; y un índice único parcial `(empresa_id, texto) WHERE tipo = 'pixel_meta'` (un Pixel no se registra dos veces) |
| `recursos` | `leyendo_hasta timestamptz` | el **cerrojo** de la lectura de un Pixel entre varios servicios (hasta cuándo es de quien lo tomó, 5 minutos; vence solo si se cae); solo lo usa `pixel_meta` (hoy es `meta_pixel_lectura.leyendo_hasta`) |
| `recursos` | `ultima_lectura_vacia_en timestamptz` | B3 guarda la hora de una lectura válida sin eventos para respetar la espera entre peticiones. En ese caso no existe una fila con `leido_en`. El vencimiento de una reserva tras una caída tampoco prueba una lectura correcta. Solo aplica a `pixel_meta`. |
| `recursos` | `padre_id uuid` (FK a `recursos`) | la foto de un ponente apunta a su ponente |
| `recursos` | `detalle text` | cargo del ponente o rol de quien da el testimonio |
| `recursos` | `url text` | video de Vimeo, enlace de privacidad y redes |
| `eventos_salida` | `intentos smallint`, `proximo_intento_en`, `error text` | reintentos con espera creciente de la Conversions API y su tope; más `UNIQUE (empresa_id, tipo, entidad_id)` para no duplicar |
| `webhooks_recibidos` | `intentos smallint`, `proximo_intento_en` | reintentos de un aviso que falló al procesarse (el diseño ya trae `procesado_en` y `error`) |
| `ia_trabajos` | `campana_id uuid` (FK a `campanas`), `publicacion_id` admite nulo y `CHECK ((publicacion_id IS NOT NULL) <> (campana_id IS NOT NULL))` | la generación de una landing es un trabajo de IA y un trabajo tiene **exactamente uno** de los dos. Lo hace la **T0 de la 024** (el módulo `ia` es del dueño); se escribe encima de la rama `fix/claves-foraneas-46`, que hoy pone las claves foráneas de `ia`: la T0 espera a que se fusione o rebasa sobre ella. **Ajuste del issue #54 (dueño, 2026-12-21, «conectarlo de verdad»; migración `ia` 0009):** el «exactamente uno» de la 0007 no admitía un trabajo de publicación que todavía no tiene su publicación (se encola antes de crearla), así que la columna `para` (`'publicacion'` o `'campana'`) dice de quién es el trabajo y el `CHECK` pasa a: campaña ⇒ `campana_id` con valor y `publicacion_id` vacío; publicación ⇒ `campana_id` vacío y `publicacion_id` vacío al encolar. `publicacion_id` tiene su clave foránea real `(empresa_id, publicacion_id)` → `publicaciones` y la llena `VincularPublicacion` (API pública de `ia`) cuando la entrega crea la publicación; las dos colas se separan por `para`, ya no por `publicacion_id IS NOT NULL` |

`recursos.tiene_permiso` hace de «aprobado» en cifras y testimonios y de «autorizó su imagen, también con IA» en un ponente; en una foto de IA vale
`false` hasta que una persona la aprueba. Los textos de marca (privacidad, WhatsApp de consultas, dominios propios, redes) son `recursos` de tipo `texto`
con un `nombre` fijo (`politica_de_privacidad`, `whatsapp_consultas`, `whatsapp_mensaje`, `dominio_propio`, `red_instagram`…) documentado en el código.

#### Primera tabla fuera del diseño: `landing_hallazgos` (aprobada por el dueño, 2026-12-16)
Los problemas que encuentra la revisión de una página: una lista que cambia de a uno (cada descarte lleva quién, cuándo y por qué), por eso no va en un `jsonb`.
- Columnas: `id uuid` (`uuidv7()`), `empresa_id`, `campana_id`, `archivo_id` (la página revisada), `tipo`, `severidad` (`bloqueante` o `aviso`), `origen` (`determinista` o `ia`), `fragmento`, `esperado`,
  `sugerencia`, `estado` (`abierto`, `descartado` o `resuelto`), `motivo_descarte`, `descartado_por`, `descartado_en`, `creado_en`.
- Claves: `PRIMARY KEY (id)`, `UNIQUE (empresa_id, id)`; **clave foránea** `(empresa_id, campana_id) → landings`, `(empresa_id, archivo_id) → archivos` y `descartado_por → usuarios.usuarios (id)`.
- **`CHECK`:** `estado <> 'descartado' OR (motivo_descarte IS NOT NULL AND descartado_por IS NOT NULL AND descartado_en IS NOT NULL)`; y el hallazgo `tipo = 'formulario'` (sin nombre y teléfono, el peor
  fallo silencioso) **no se puede descartar** (`CHECK (tipo <> 'formulario' OR estado <> 'descartado')`).
- Seguridad por fila `por_empresa`; `crm_app`: `SELECT, INSERT` y `UPDATE (estado, motivo_descarte, descartado_por, descartado_en)`; nadie borra. Los hallazgos vigentes son los de `archivo_id = landings.archivo_id`;
  una revisión nueva inserta filas nuevas y las viejas quedan como historia.

#### La segunda tabla fuera del diseño: `pixel_conteos` (aprobada por el dueño, 2026-12-17)
El historial por hora de lo que Meta contó en cada Pixel (hoy `meta_pixel_conteo`). Un dato de series que ninguna tabla del diseño puede guardar.
- Columnas: `empresa_id`, `pixel_recurso_id`, `evento text` (solo `Etapa_*`, `PageView` y `Lead`), `hora timestamptz` (truncada a la hora), `conteo bigint CHECK (conteo >= 0)` y `leido_en timestamptz`.
- **Clave primaria `(empresa_id, pixel_recurso_id, evento, hora)`**: único por empresa, Pixel, evento y hora. **Clave foránea** `(empresa_id, pixel_recurso_id) → recursos (empresa_id, id)`. **Ningún dato de personas.**
- Seguridad por fila `por_empresa`; `crm_app`: `SELECT`, `INSERT` y `UPDATE (conteo, leido_en)` (Meta corrige las horas recientes); nadie borra. Sin purga: son pocas filas por Pixel y hora; si crece, se decide aparte.
- **`meta_pixel_lectura` no se suma: sale de aquí.** `leido_hasta` = la mayor `hora`; `primera_lectura` = el menor `leido_en`; `ultima_ok` = el mayor entre `leido_en` y `recursos.ultima_lectura_vacia_en`; `nombre` = `recursos.detalle`; `leyendo_hasta` = la columna del cerrojo en `recursos` (4.3).
  Lo que no cabe en una fila: `ultima_lectura`, `resultado` y `motivo` de una lectura **fallida**. Quedan en la **auditoría de `anuncios`** (acción `lectura_pixel`, con el motivo resumido, sin token ni respuesta de Meta) **solo cuando
  el resultado cambia** (de bien a mal y de mal a bien), así que la pantalla muestra «OK» o el último motivo sin una fila por lectura. Diferencia con hoy: el motivo de un fallo se ve desde que cambió, no en cada intento.

### 4.4 Las 34 tablas de la versión anterior: dónde vive ahora cada una
| # | Tabla que se sumaba | Dónde vive ahora | Clase |
|---|---|---|---|
| 1 | `pixeles` | **un solo lugar:** `recursos` tipo `pixel_meta` (`texto` = el id, `detalle` = su nombre, `marca_id`); el por defecto de la cuenta: `cuentas_anuncios.pixel_recurso_id`; el elegido por landing: `landings.pixel_recurso_id` | tabla del diseño |
| 2 | `pixel_conteos` | **la tabla `pixel_conteos`** (descrita arriba) | **aprobada: la segunda fuera del diseño** |
| 3 | `pixel_lecturas` | sale de `pixel_conteos` (última hora leída, `leido_en`), de `recursos.leyendo_hasta` (cerrojo) y de la auditoría de `anuncios` (el motivo de un fallo) | columna y tabla del diseño |
| 4 | `conversiones_meta` | `eventos_salida` (`tipo` `meta_lead` o `meta_registro_completo`, `entidad_id` = el lead, `contenido` = el cuerpo, `enviado_en`) | tabla del diseño |
| 5 | `cuentas_externas` | `conversaciones_api::empresa_del_canal(plataforma, id_externo)` de chats, que devuelve solo `(EmpresaId, CanalId)` y se llama **después** de comprobar la firma | **X5: lo da chats** |
| 6 | `landing_comprobaciones` | `landings.abrio_en`, `meta_visto_en`, `meta_visto_por` y `prueba_en` | columna del diseño |
| 7 | `landing_versiones` | `landings.archivo_id` y `archivo_aprobado_id` (la historia queda en `archivos`, sin numerar) | **X1 resuelta: sin tabla** |
| 8 | `landing_revisiones` | `landings.revision_estado`, `revision_huella` y `revisada_en` (un solo dato vigente por landing) | columna del diseño |
| 9 | `landing_hallazgos` | **la tabla `landing_hallazgos`** (descrita arriba) | **X2 resuelta: fuera del diseño** |
| 10 | `formulario_opciones` | `formulario_preguntas.opciones jsonb` | columna del diseño |
| 11 | `landing_planes` | una sola entrada: el `producto` de la campaña (precio y moneda) y `landings.link_pago`; otro nivel (VIP) es otro producto con su campaña | **X3 resuelta: sin tabla** |
| 12 | `landing_medicion` | `landings.pixel_recurso_id` (o el de la cuenta), `landings.prefijo_eventos` y `landings.etapas` | columna del diseño |
| 13 | `landing_visitas` | `landings.abrio_en` (llega la etapa «entró» desde el dominio de la página) | columna del diseño |
| 14 | `landing_etapas` | no se guarda: el Pixel de Meta las cuenta | **X4 resuelta: sin tabla** |
| 15 | `marcas_prueba` | una marca firmada con HMAC (`hmac`, `sha2`, `hex`) con la campaña y 24 horas de vida; no se guarda | se calcula |
| 16 | `pruebas_recibidas` | `landings.prueba_en` y la auditoría de campañas (dominio y quién la pidió) | columna del diseño |
| 17 | `atribuciones` | `leads.campana_id`, `leads.origen`, `leads.datos_originales` (UTM, `fbclid`, `fbp`, `fbc`); «una vez por contacto» = `DISTINCT contacto_id` | sale de seguimiento; se calcula |
| 18 | `textos_consentimiento` | `landings.consentimiento jsonb` | columna del diseño |
| 19 | `campana_formularios_meta` | `campanas.id_externo` (la campaña de Meta que trae el lead al leerlo; **se confirma en la referencia oficial de Lead Ads antes de la tarea**) | columna del diseño |
| 20 | `landings_publicas` | ubicar la empresa de un `codigo` público: política de lectura sobre `campanas` (4.8), con un puerto que devuelve solo los ids | **X5 resuelta: política** |
| 21 | `registros_recibidos` | `leads (empresa_id, origen, id_externo)` ya es único y `id_externo` = `registro_id`; las diferencias de calificación van a las trazas | sale de seguimiento |
| 22 | `topes_de_registro` | contador en memoria por campaña y minuto (se reinicia al reiniciar y no se comparte entre instancias) | se calcula |
| 23 | `marcas_kit` | `recursos` tipo `texto` con nombre fijo, y `url`: WhatsApp de consultas, redes, dominios propios, privacidad (`tiene_permiso = false` = «borrador», que el kit avisa como hoy) y **`embudo_por_defecto` de la marca** (el JSON de sus etapas, que se lee y se escribe entero; si no hay, la constante del código) | tabla del diseño |
| 24 | `ponentes` | `recursos` tipo `ponente` (`nombre`, `texto` = bio, `detalle` = cargo, `tiene_permiso` = autoriza IA y, con `permiso_vence_el`, hasta cuándo); **cuáles salen en cada landing y en qué orden lo lleva el brief** (`ia_trabajos.entrada`: lista ordenada de `recurso_id`), no la tabla | tabla del diseño |
| 25 | `ponente_fotos` | `recursos` tipo `foto` con `padre_id` = el ponente y `archivo_id` | tabla del diseño |
| 26 | `cifras` | `recursos` tipo `cifra` (`nombre` = etiqueta, `texto` = valor, `tiene_permiso` = aprobada) | tabla del diseño |
| 27 | `testimonios` | `recursos` tipo `testimonio` (`nombre` = autor, `texto`, `url` = Vimeo, `tiene_permiso` = aprobado) | tabla del diseño |
| 28 | `plantillas_cuestionario` | las dos de hoy como datos del código; «guardar como plantilla» = **copiar el cuestionario de otra campaña** | sale del código |
| 29 | `referencias_marca` | `recursos` tipo `referencia` con `archivo_id` (captura PNG) | tabla del diseño |
| 30 | `medios_evento` | `recursos` tipo `foto` o `video` de la marca (`url` para Vimeo); **cuáles usa cada landing lo lleva el brief** (`ia_trabajos.entrada`: listas de `recurso_id` de fotos del ponente, del público, videos y fotos con IA), como hoy `medios` del brief | tabla del diseño |
| 31 | `generaciones` | `ia_trabajos` (+ `campana_id`): `estado`, `entrada` = el brief, `resultado` = el informe (etapa, controles, avisos, rondas, tokens, causa) | tabla del diseño |
| 32 | `diseno_archivos` | dentro del zip guardado en `archivos`, en `_fuentes/` (no se sirve; se usa para pedir cambios, retomar y comparar) | tabla del diseño |
| 33 | `ajustes` | `landings.ajustes jsonb` | columna del diseño |
| 34 | `fotos_ia` | una foto propuesta es un `archivo` ligado en `ia_trabajos.resultado`; al aprobarla una persona nace su `recursos` tipo `foto` con `tiene_permiso = true` | tabla del diseño |

**Pérdidas que quedan (lista final).** Se revisó cada función que existe hoy en el proyecto de origen; lo que cabe en las tablas del diseño se **conservó** (ponentes y medios elegidos por landing en el brief; varios Pixels por marca con
uno elegido por landing; embudo por defecto de la marca en `recursos`; aviso de privacidad en borrador con `tiene_permiso`; el marcado automático de la comprobación 2 con un trabajo que lee a Meta). Solo quedan estas (la última función que parecía perderse, el historial por hora del Pixel, se conservó con `pixel_conteos`):
1. **El motivo de cada lectura fallida de Meta** (hoy `meta_pixel_lectura.resultado` y `motivo` en cada intento): solo se guarda cuando cambia el resultado (auditoría de `anuncios`). El historial por hora **ya no se pierde**: es `pixel_conteos`.
2. **La historia numerada de la página** (X1, resuelta por el dueño): queda la página en edición y la última aprobada.
3. **El recorrido propio de las visitas** (X4, resuelta por el dueño): basta el Pixel de Meta.
4. **Varias entradas por evento** (X3, resuelta por el dueño): una sola por landing.
5. **Varias versiones del cuestionario:** no hay; una pregunta se retira y se crea otra (4.8). Lo que se perdía, el sentido de respuestas ya guardadas, no se pierde.
Dejaron de ser pérdidas: elegir los ponentes de cada landing, los medios por landing, los varios Pixels, el embudo de la marca, el aviso de privacidad en borrador, la marca de prueba (hoy tampoco se invalida antes de su plazo) y el
tope de registros (hoy no existe; es una mejora nueva).

### 4.5 Las excepciones: lo que decidió el dueño (2026-12-16 y 2026-12-17)
| # | Qué era | Decisión del dueño |
|---|---|---|
| X1 | `landing_versiones` (historia numerada de la página) | **Sin tabla.** Basta la página en edición y la última aprobada (`landings.archivo_id` y `archivo_aprobado_id`); el link inmutable usa los primeros 12 caracteres de la huella |
| X2 | `landing_hallazgos` | **Sí, se crea.** Es **una de las dos tablas fuera del diseño** de la 024 (la otra es `pixel_conteos`): clave foránea a su landing, `descartado_por` → `usuarios.usuarios (id)` y `CHECK` de que descartar lleva quién, cuándo y motivo. La revisión misma (estado, huella, cuándo) va en columnas de `landings` |
| X3 | `landing_planes` (varias entradas) | **Sin tabla.** Una sola entrada por landing; si un evento necesita VIP, es otro producto con su campaña |
| X4 | `landing_etapas` (recorrido propio) | **Sin tabla.** Basta el Pixel de Meta; se quita `POST /l/{codigo}/etapas` |
| X5 | ubicar la empresa de un código público o un `page_id` sin sesión | **Política de lectura** (decisión técnica del coordinador, con el precedente de `conversaciones.linea_del_cliente`): solo deja ver la fila cuyo código o `page_id` se fijó en la transacción; ver 4.8 |
| X6 | `pixel_conteos` (el historial por hora del Pixel) | **Sí, se guarda** (2026-12-17): **una sola tabla**, no dos; el estado de la lectura sale de ella, de un cerrojo en `recursos` y de la auditoría |

### 4.6 Seguridad por fila y privilegios
Todas las tablas nuevas con `ENABLE` y `FORCE ROW LEVEL SECURITY` y la política `por_empresa` (como `usuarios`, `contactos` y `seguimiento`), salvo `webhooks_recibidos`
(global en el diseño; `empresa_id` nulo hasta saberlo; ninguna ruta HTTP lee su `contenido`; la única lectura es la **lista de avisos con error** de la propia empresa —id, fecha, proveedor, motivo e intentos—, que filtra por `empresa_id` en el caso de uso porque la tabla no tiene seguridad por fila, y se prueba fallando con otra empresa). `crm_app`: `SELECT, INSERT, UPDATE` donde hace falta (`landing_hallazgos`: `UPDATE` solo de las columnas del descarte); nadie borra, salvo la purga de
`webhooks_recibidos` y de `eventos_salida` ya enviados. La copia exacta (`contenido`) de un aviso se guarda solo si la firma es válida.

### 4.7 Lo de otros que esta spec usa sin tocar
`leads` (`origen`, `id_externo` único por `(empresa_id, origen, id_externo)`, `datos_originales`), `lead_respuestas`, `consentimientos` (quien se dio de baja y vuelve a marcar
queda **aceptado otra vez**: lo hace seguimiento), `oportunidades` (**nacen sin asesor**), `archivos`, `ia_*`, `productos`, `eventos`, `fechas_evento` e `inscripciones`. **Interesados no tiene tablas
nuevas** (seguimiento los resuelve con contactos, consentimientos, leads, oportunidades y mensajes; el evento sale de `leads.campana_id` y `campanas.producto_id`) y lo hará cuando campañas y eventos estén
en `main`: **la 024 no depende de una API de interesados**: quien deja sus datos y no termina es un lead normal (sección 9).

### 4.8 Las dos reglas que sostienen la base sin tablas
**Editar preguntas (sin cuestionario congelado, sin tabla de versiones y sin consultar respuestas).** La regla no mira si hay respuestas (entre la consulta y la edición puede entrar una): mira el **estado de la campaña**.
- **Mientras la campaña está en `borrador`:** la pregunta se edita **en su sitio**. No puede haber respuestas reales (solo se registra en una campaña publicada; una inscripción de prueba no guarda respuestas).
- **Desde que se publica por primera vez** (`publicada` o `terminada`): **toda edición retira la pregunta** (`retirada_en = now()`, no se borra) **y crea otra fila** con la definición nueva, **siempre**, aunque no tenga
  respuestas. La retirada deja de salir en la página y de exigirse; sus respuestas conservan su sentido porque su fila no cambia, y se siguen calificando con **su** definición. El índice único parcial deja libre su `orden`.
- **Carrera entre publicar y editar:** las dos órdenes toman el candado de la fila de la campaña (`SELECT … FOR UPDATE`) y la edición decide **bajo ese candado**: si ya está publicada, retira y crea; si sigue en
  borrador, edita en su sitio, y el publicar que esperaba ve después la pregunta ya editada. No puede quedar una pregunta editada en su sitio con una respuesta debajo. Una prueba lo ejerce con dos pedidos a la vez.
- **Efecto en la página:** cambiar las preguntas deja vieja la revisión (la huella incluye el cuestionario) y pide regenerar o subir otra página; mientras no se apruebe la nueva se sigue sirviendo la
  aprobada, que todavía manda las preguntas anteriores.
- **Un envío con una pregunta retirada** viene de la página anterior: se acepta, se valida y se califica con la definición de esas preguntas, y **no se le exigen las preguntas nuevas**. Un envío sin ninguna
  pregunta retirada se valida contra las activas.

**Política de lectura pública por código (X5), solo en `campanas`.** Mismo patrón que `conversaciones.linea_del_cliente` (`0001_conversaciones.sql:291`): una política `FOR SELECT` adicional en `campanas.campanas`
que deja ver solo la fila cuyo `codigo` coincide con lo que fijó la transacción (`app.codigo_publico`) y que está `publicada`, más una función `SECURITY INVOKER` que fija y lee en una sola sentencia, con `EXECUTE`
solo para `crm_app`. El puerto que la usa (`campanas-api::ubicar_publica(codigo) -> Option<(EmpresaId, CampanaId)>`) **devuelve solo los ids**. El `page_id` de un aviso de Meta **no** usa una política: chats da
`conversaciones_api::empresa_del_canal(plataforma, id_externo) -> Result<Option<(EmpresaId, CanalId)>, ErrorAlmacen>`, que se llama **solo después de comprobar la firma** del aviso. **Pruebas de seguridad (demostradas fallando):**
1. **Sin código fijado no se ve nada:** la misma consulta sin `app.codigo_publico` devuelve 0 filas.
2. **Con el código de otra campaña no se ve esta:** fijar el código de la campaña B no deja leer la A.
3. **Una campaña no publicada no se ve:** `borrador` y `terminada` devuelven 0 filas aunque el código sea el suyo.
4. **Nunca se listan varias:** sin `WHERE codigo`, con el código fijado se ve **una** fila como máximo, y `SELECT *` de toda la tabla devuelve 0 o 1; un código con comodines (`%`, `_`) no coincide con otros.
5. **`empresa_del_canal` solo después de la firma:** un aviso con firma ausente o mala no llama al puerto (se comprueba con un doble que falla si lo llaman).
Además, la política es de **solo lectura** y el puerto no devuelve datos personales.

## 5. El agente de diseño (arnés por rondas)
**Principio** (spec 012 §7): «la IA no hace, el sistema ejecuta». El modelo solo devuelve texto; el arnés valida y guarda.
- **Una ronda** es una llamada a `ServicioIa::texto` con `Tarea::Texto`: `instrucciones` = el prompt del diseñador (el `prompt-sistema.md` migrado,
  el contrato del kit sin lo de coordinación, `PRODUCT.md` y `DESIGN.md` de la marca); `entrada` = JSON con el brief, las secciones posibles y sus
  avisos, los medios disponibles, las fichas de referencia y del molde, el diseño actual (las fuentes dentro del zip vigente, carpeta `_fuentes/`), el resultado de la última revisión y,
  si hay, los hallazgos del QA; `imagenes` = la hoja de fotos y hasta 3 capturas (primera pantalla de celular y escritorio, o las de una página donde
  algo falló); `esquema_json` = `{ resumen, archivos: [{ ruta, contenido }] }`.
- **Qué hace el arnés con la respuesta:** 1) valida el JSON (un reintento si es inválido, como `Sesion::redactar` de publicaciones); 2) rechaza toda ruta
  fuera de `tema.css`, `landing/`, `<variante>/`, `secciones/`, `registro/Cabecera` y `gracias/` (nunca el kit, `evento` ni `cuestionario` ni los ajustes);
  3) comprueba que cada plantilla compila y que **solo llama a las macros del kit** (los datos no se escriben a mano); 4) arma el zip con las fuentes en `_fuentes/` (que nunca se sirve) y lo guarda en `archivos`;
  5) corre la revisión (sección 6); 6) si falla un control que bloquea, abre otra ronda con la lista, hasta el tope.
- **Topes** (configuración; arrancan con los de hoy): 1 ronda inicial y hasta **4 revisiones** (`MAX_REVISIONES`), hasta **2 rondas de QA visual**
  (`RN_QA_VISUAL_RONDAS`), un tiempo máximo y un tope de tokens por generación. Los «120 pasos» de Codex contaban comandos y ediciones; aquí no
  existen y se reemplazan por estos topes (**cambio de comportamiento**, anotado).
- **Consentimiento de la landing:** el diseñador no escribe el texto de la casilla: lo pone el kit desde `landings.consentimiento` (texto, versión y lo que cubre). La campaña **no se publica** si no cubre al menos una finalidad (`promociones` o `recordatorios`) por un canal (`whatsapp` o `email`).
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
  una migración fusionada no se edita). **`archivos` es del dueño, como `ia`: lo hace la T0 de esta spec** (se avisa a las otras sesiones por ser un módulo compartido). S3 o R2 después: lo decide el adaptador de
  `archivos`, no esta spec.
- **JS del kit (pregunta 6):** archivos planos en `generador-outbound/kit/js/`, con el mismo contrato de `CONTRATO-REGISTRO.md` ya unificado (sección 9). **Cambios por la pregunta 30 (b):**
  1) el motor **pone la casilla de consentimiento en el primer paso**, con nombre y WhatsApp, desmarcada por defecto, con el texto y la versión que trae la landing; no deja avanzar ni manda nada sin ella (hoy la añadía al
  final del último paso: `consentimiento_datos` desaparece); 2) al terminar el paso 1 manda `completo = false` (con la casilla) y al terminar todo `completo = true`, con **el mismo `registro_id`**; 3) si la persona cambia el teléfono
  después del primer envío, **genera un `registro_id` nuevo**; si el receptor responde 409 `registro_nuevo`, genera otro y reenvía **una sola vez**; 4) el Pixel manda `Lead` y `CompleteRegistration` solo al completar (no en el
  parcial); 5) el formulario corto (un solo paso) pone la casilla en ese paso y manda solo el completo. La revisión suma un control que **bloquea**: `casilla_paso_1` (casilla en el primer paso junto al contacto, desmarcada, y sin envío
  sin ella), y `cuestionario_*` y `crm` comprueban parcial y luego completo con el mismo `registro_id`.

## 8. Rutas
**Con sesión** (`/v1/empresas/{e}/…`, `exigir_sesion`, `Actor` y 404 para lo ajeno; los `GET` son consultas y el resto comandos). Errores: 422
`dato_invalido` (con `campo`), 409 `conflicto_version`, `campana_publicada`, `paso_fuera_de_orden`, `falta_para_publicar` (con `motivo`),
`aprobar_bloqueada` (con motivos) y `empresa_suspendida`; 404 `no_existe`; 403 `sin_permiso`; 401 `no_autenticado`; 503.

| Ruta | Permiso | Qué hace |
|---|---|---|
| `GET campanas?estado&marca_id&cuenta_id&buscar&cursor&limite` | `campanas:ver` | listado con avance (pasos hechos de 6) y acción pendiente |
| `GET campanas/{c}` · `POST campanas` · `PATCH campanas/{c}` | `ver` · `manejar` | ficha, crear y editar con `version` |
| `PUT campanas/{c}/landing` | `campanas:manejar` | titular, descripción, registro, enlace de pago de la entrada, dirección, etapas, consentimiento, cuestionario (preguntas, opciones con puntos y `descalifica`, puntaje mínimo, filtro; una pregunta con respuestas se retira y se crea otra, 4.8) |
| `GET campanas/{c}/pasos` · `POST campanas/{c}/pasos/{paso}` | `ver` · `manejar` | los seis pasos y completar el que toca (4 y 5) |
| `POST campanas/{c}/prueba` | `campanas:manejar` | el enlace «Abrir la página para probar» con su marca (24 h) |
| `POST campanas/{c}/comprobaciones/{clave}` | `campanas:manejar` | «Ya lo vi en Meta» y volver a comprobar |
| `POST campanas/{c}/publicar` · `POST campanas/{c}/terminar` | `campanas:publicar` | publicar y terminar la campaña |
| `POST campanas/{c}/landing/pagina` (multipart) | `campanas:manejar` | **subir** una página (HTML o zip): pasa a ser la vigente |
| `GET campanas/{c}/landing/revision` · `POST campanas/{c}/landing/revision` | `ver` · `manejar` | resultado de la revisión de la vigente y relanzar |
| `POST …/revision/hallazgos/{h}/descartar` · `POST campanas/{c}/landing/aprobar` | `manejar` | descartar con motivo y aprobar (el cuerpo trae la opción → fecha del selector, que se monta en el HTML final) |
| `GET campanas/{c}/landing/html-final?formato=fragmento` | `campanas:ver` | la página aprobada y montada de una subida (reproducible: mismo `sha256`) |
| `POST campanas/{c}/generaciones` | `landings:generar` | pedir la landing con IA: crea un `ia_trabajos` (202; idempotente por clave) |
| `GET campanas/{c}/generaciones/{t}` · `POST …/cancelar` | `ver` · `generar` | avance por etapa, informe y cancelar (el `{t}` es el id del trabajo) |
| `POST campanas/{c}/generaciones/{t}/cambios` · `…/reintentar` | `landings:generar` | pedir cambios sobre la vigente y retomar |
| `GET campanas/{c}/landing/descargar` | `campanas:ver` | el zip vigente |
| `PUT campanas/{c}/ajustes` · `GET …/ajustes` | `manejar` · `ver` | el editor visual (lista cerrada de propiedades) |
| `POST marcas/{m}/recursos` (multipart) · `GET marcas/{m}/recursos` · `PATCH marcas/{m}/recursos/{r}` | `marcas:manejar` · `marcas:ver` | la biblioteca de la marca (`recursos`): ponentes, fotos, cifras, testimonios, videos, referencias y textos |
| `POST campanas/{c}/fotos-ia` · `POST campanas/{c}/fotos-ia/{archivo}/aprobar` | `landings:generar` | proponer una foto con IA (queda en el resultado del trabajo) y aprobarla una por una (nace su `recurso`) |
| `POST cuestionarios/proponer` · `POST campanas/{c}/cuestionario/copiar` | `landings:generar` · `manejar` | cuestionario propuesto por IA y copiar el de otra campaña (reemplaza las plantillas) |
| `GET anuncios/cuentas` · `POST anuncios/cuentas` · `PATCH anuncios/cuentas/{a}` | `anuncios:ver` · `anuncios:manejar` | cuentas (sin `secreto_ref`) |
| `GET anuncios/avisos?con_error=true` | `anuncios:ver` | los avisos de Meta de la empresa que quedaron con error (por ejemplo `sin_consentimiento_declarado`), sin su contenido |
| `GET anuncios/cuentas/{a}/pixel/lecturas` | `anuncios:ver` | lo que Meta cuenta del Pixel de la cuenta (se pide al momento) |

**Públicas, sin sesión** (en `campanas`, `captacion` y `webhooks`; se montan **fuera** de `exigir_sesion`, con `con_capas` de `plataforma` y
`con_cors` con los orígenes de `config`):

| Ruta | Qué hace |
|---|---|
| `GET /l/{codigo}/` y `/l/{codigo}/{*resto}`; `GET /l/{codigo}/v/{huella}/{*resto}`; el dominio propio con su ruta | sirve la página aprobada o, con la huella de su archivo, esa exacta; caché larga solo para lo inmutable; el mismo 404 en todo fallo |
| `GET /l/{codigo}/medicion.js` | el guion de una página subida, con la configuración vigente y **sin** secretos (las etapas van al Pixel de Meta) |
| `POST /l/{codigo}/registro` | **receptor único** (sección 9); 202 con cuerpo fijo; 413, 422 y 429 |
| `GET /webhooks/meta` · `POST /webhooks/meta` | verificación de Meta y aviso firmado (sección 10) |

Las públicas no devuelven ids internos, nombres de empresa ni mensajes de la base; el cuerpo de un 404 y el de un 202 son siempre los mismos.

## 9. Receptor único de registro (`captacion`) y landing pública
**Contrato** (reemplaza `IntakeRequest` y `EnvioRegistro`; se parte del segundo, que ya lleva `registro_id`, parcial y final, idempotencia y
`event_ids`): `registro_id`, `pagina`, `paso`, `completo`, `respuestas` (`{id de pregunta: texto | lista | booleano}`), `utm`,
`fbclid`, `fbp`, `fbc`, `event_ids`, `consentimiento_version` (debe ser la de la landing, si no 422) y `acepta_privacidad` (la casilla, **marcada en los dos envíos**), `marca_prueba?`, `enviado_en`. **Los dos guiones** (el motor del kit y el de una
página subida) mandan este mismo cuerpo; el guion de Systeme.io detecta nombre, teléfono, correo y sesión como hoy y arma las `respuestas`.
- **Orden fijo, lo barato primero:** tope de cuerpo (capa de `plataforma`) → semáforo de pedidos a la vez → campo trampa (si viene lleno: 202 sin
  crear nada) → ubicar la campaña por `codigo` (política de lectura (4.8); sin ella, el mismo 404) → fijar la empresa → validar → **casilla marcada (si no, 422 y nada se guarda)** → tope por campaña y
  ventana (contador en memoria, con `Retry-After`; el parcial y el completo cuentan cada uno) → ¿marca de prueba válida (firma y 24 horas)? → seguimiento.
- **Validar y recalcular:** carga el cuestionario de la campaña; valida cada respuesta con las reglas de hoy (obligatorias, correo, WhatsApp de 9 dígitos, opciones que existen, palabra de confirmación sin tildes
  ni mayúsculas), **en un parcial solo las del paso enviado**; **en un completo calcula `calificado` y `puntaje` con `calificar`** (ninguna opción que descalifique y puntaje ≥ mínimo; sin filtro, todo registro
  completo califica) e **ignora** lo que diga el navegador; si difiere, lo anota en las trazas (sin datos personales). En un parcial `calificado` y `puntaje` van **nulos** (`Option` en la firma real).
- **Casilla de consentimiento en el primer paso:** la casilla va **con los datos de contacto**, no al final. Sin casilla marcada **no se manda ni se guarda nada**: la página no envía y, si llegara un envío sin ella, el receptor
  responde 422 sin guardar. El consentimiento (`version`, `texto` y lo que `cubre`: finalidad y canal) sale de `landings.consentimiento` y la IP, de la conexión (detrás del proxy, de la cabecera que diga `config`, nunca del cuerpo).
- **Antes de llamar, el receptor valida lo que seguimiento no comprueba:** `campana_id` y `producto_id` salen de la campaña publicada que ubicó por su código (nunca del cuerpo), con su marca; la cobertura del consentimiento sale de `landings.consentimiento` con los tipos de `kernel`, versión de 1 a 40 y texto de 1 a 2 000 caracteres; el origen respeta el tope de 1 a 300 caracteres por campo (`OrigenLanding` ya trae `utm_term`: se manda con el resto). Cuando existan las claves foráneas de `leads` a `campanas`, también las valida la base. **Una marca archivada se acepta** (el lead se guarda); solo se rechaza una inexistente o de otra empresa. Si el contacto ya tenía una oportunidad abierta de esa marca, **seguimiento deja una nota en su historial** y el receptor no hace ni duplica nada.
- **Llamada a seguimiento (no de prueba):** `RegistrarDesdeLanding` con `completo` tal como llegó, `id_externo = registro_id`, la marca y el producto de la campaña y el origen (`utm_*`, `fbclid`, `fbp`, `fbc`;
  `ctwa_clid` si llega). Resultados: `Creado { completo }`, `Completado` o `SinCambios`. **El mismo `registro_id` llega primero con `completo = false` y después con `completo = true`, y completa el mismo lead.**
  Un parcial repetido o que llega tarde da `SinCambios`: no cambia nada. Errores: `SinConsentimiento` → 422; `DatoInvalido { campo }` → 422 con el campo; `EmpresaNoDisponible` → 404 uniforme; `IdExternoDeOtroRegistro` → 409 `registro_nuevo`; `Almacen` → 503 (se puede reintentar con el mismo `registro_id`).
- **Los tres efectos de un envío completo** (solo si **calificó** y no es de prueba): inscripción en eventos (si la campaña tiene `fecha_evento_id`, por la respuesta de tipo `sesion` o la única fecha), las dos filas de la
  Conversions API en `eventos_salida` y la confirmación por WhatsApp. **No dependen del resultado:** con un envío completo el receptor **los intenta siempre** (también con `SinCambios`), porque pudo caerse entre
  `Completado` y la inscripción. **Diferencia deliberada con la firma:** seguimiento propone dispararlos solo con `quedo_completo()`; con eso, un reintento tras una caída ya recibe `SinCambios` y nunca recuperaría lo que quedó a medias. Como los tres son idempotentes por el lead, intentarlos de más no daña. Cada uno es **idempotente por el lead**: la inscripción por `(lead, fecha)` (en eventos, `UNIQUE (empresa_id, fecha_evento_id, contacto_id)`); `eventos_salida` por su `UNIQUE (empresa_id,
  tipo, entidad_id)`; `EncolarPlantilla` con la clave `confirmacion:{lead_id}`. **Un parcial no dispara ninguno.** La atribución no se guarda: la campaña queda en `leads.campana_id`.
- **Recuperación si nadie reintenta (cabe en `eventos_salida`, sin tabla nueva):** antes de llamar a seguimiento, un envío **completo** deja **una fila** en `eventos_salida`: `tipo = 'registro_completo'`, `entidad_id = registro_id`,
  `contenido` = lo ya validado que hace falta para repetir los pasos (incluye nombre y teléfono, que son datos personales), `UNIQUE (empresa_id, tipo, entidad_id)` (un reintento no la duplica). El receptor hace los pasos en el
  mismo pedido (camino normal) y, al terminar todos, pone `enviado_en` y **borra los datos personales del `contenido`**. Si se cae a medias y la persona no reintenta (cerró la página), el **trabajador** toma las filas con `enviado_en`
  vacío y `proximo_intento_en` vencido (`FOR UPDATE SKIP LOCKED`, con espera creciente) y **repite los pasos**, que son idempotentes. Tras el tope de intentos queda `error` y se borran igual los datos personales (el registro se
  revisa a mano). Una prueba comprueba que, terminado, el `contenido` ya no trae datos personales.
- **Teléfono corregido entre el primer y el último paso:** seguimiento responde `IdExternoDeOtroRegistro` y **no guarda** (su documentación dice que «el receptor lo reintenta con un `id_externo` nuevo»: **aquí lo hace la página**, porque cambiarlo en el servidor rompería el vínculo entre el parcial y el completo). **Regla nuestra:** el JS de la landing genera un `registro_id` nuevo cuando cambia el teléfono. **Respaldo:**
  el receptor devuelve a la página un error propio (409 `registro_nuevo`) que la hace generar otro `registro_id` y reenviar **una sola vez**. El lead incompleto del teléfono viejo se queda.
- **Registro parcial = lead normal:** quien deja sus datos y no termina **se guarda ya** como lead (con `completo = false`) por `RegistrarDesdeLanding`; no hay tablas ni API de interesados (seguimiento los resuelve aparte, con
  campañas y eventos en `main`).
- **Prueba:** si la `marca_prueba` es válida y de esa campaña, solo se escribe `landings.prueba_en` (y la auditoría) y se responde como éxito; el Pixel de la página
  tampoco manda `Lead` ni «Se registró» en una prueba (lo hace el guion de medición).
- **Respuesta fija:** 202 con el mismo cuerpo exista o no la persona; los errores de seguimiento se traducen sin revelar nada. **Única excepción:** el 409 `registro_nuevo` (quien lo recibe ya tiene el `registro_id`, que no se adivina).
- **Qué NO hace:** no usa cookies de sesión, no identifica por IP salvo para el consentimiento, y no registra teléfonos ni nombres en trazas.
- **Números iniciales** (por configuración; pregunta 11): cuerpo 16 KB, 5 pedidos a la vez por campaña y **60 personas por minuto por campaña**; el parcial y el completo cuentan cada uno, así que el tope configurado es de **120 pedidos por minuto** por campaña (dueño, 2026-12-17).
- **Etapas del recorrido:** no hay `POST /l/{codigo}/etapas` (X4: basta el Pixel de Meta); la página manda sus etapas al Pixel y nada más.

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
4. **Ubicar la empresa:** **después de comprobar la firma**, con `conversaciones_api::empresa_del_canal(plataforma, id_externo)` (el `page_id` de `canales`; devuelve solo los ids); sin empresa, el aviso termina en `sin_empresa`.
5. **Procesar fuera del pedido:** un trabajador supervisado, acotado con semáforo, cancelable y con apagado ordenado (ARCH-07) toma los pendientes con
   `FOR UPDATE SKIP LOCKED` y llama a quien registró el proveedor (`webhooks-api::ProcesadorDeAvisos`). `captacion` registra el de `leadgen`; **chats
   registra el suyo para los mensajes de WhatsApp** (su origen `(c:código)` y `ctwa_clid` no se tocan aquí). Éxito = `procesado_en`; fallo = `error` corto
   sin datos personales, `intentos + 1` y espera creciente hasta un tope; empresa suspendida = `empresa_suspendida` sin reintento.
6. **Lead Ads:** el procesador toma `leadgen_id` y `form_id`; busca la campaña por el id de campaña de Meta que trae el lead (`campanas.id_externo`; **se confirma en la referencia oficial de Lead Ads Retrieval antes de la tarea**: si Meta no lo devuelve, se pide una columna nueva con el id del formulario, no una tabla); pide los datos a la
   Graph API simulada con el token de la integración (`secreto_ref`, leído por `anuncios-api`) usando `plataforma::cliente_http`, a la que se le suma
   `get_json` con el mismo tiempo máximo, tope a la vez y tope de bytes; y entrega a seguimiento con `via = FormularioMeta`, `id_externo = leadgen_id` y `completo` (que la firma real fuerza a verdadero para esta vía). **El consentimiento lo declara la campaña** (pregunta 31, dueño, 2026-12-17): el procesador manda a seguimiento el `landings.consentimiento` de esa campaña (texto, versión y cobertura copiados de Meta). **Si la campaña no lo declaró**, el aviso no crea lead: queda en `webhooks_recibidos` con `error = 'sin_consentimiento_declarado'`, sin reintentos automáticos, **visible** en la lista de avisos con error y **reprocesable**: al guardar el consentimiento de una campaña, el comando llama a `webhooks-api::reprocesar(empresa, 'sin_consentimiento_declarado')`, que pone `intentos = 0`, `proximo_intento_en = now()` y limpia el error de esos avisos (los que sigan sin campaña declarada vuelven a quedar igual). Dentro de la retención de 90 días. La fila `landings` de una campaña solo por Meta no tiene página: lleva el titular y la descripción de la campaña (obligatorios en el diseño), `registro = formulario` y sin archivo. Sin campaña se conserva el aviso hasta 90 días y se reprocesa al vincular una campaña con consentimiento (decisión del dueño del 18 de diciembre).
7. **Conversions API (cola):** al completarse un registro (sección 9) el receptor escribe en `eventos_salida` (`tipo` `meta_lead` y `meta_registro_completo`, `entidad_id` = el id del lead, `UNIQUE (empresa_id, tipo,
   entidad_id)`) por `webhooks-api`; el `event_id` es el del Pixel del navegador (si no lo mandó, se genera uno) y el `Pixel` sale de `landings.pixel_recurso_id` o, si es nulo, de `cuentas_anuncios.pixel_recurso_id`. El trabajador toma
   las no enviadas cuyo `proximo_intento_en` ya pasó con `SKIP LOCKED`, arma el cuerpo (contacto en hash SHA-256 con `sha2`, normalizado como pide Meta; `fbp`, `fbc`,
   IP y agente de usuario), llama al servicio simulado y pone `enviado_en`; con error suma `intentos`, guarda `error` y reintenta con espera creciente hasta un tope. Al enviar, el
   `contenido` se reduce a lo que no es personal; los enviados se purgan a los 90 días.
8. **Lectura del Pixel (periódica y manual, como hoy en `LecturasMeta` y `TareaLecturaMeta`):**
   - **Quién y cuándo:** un trabajo supervisado y acotado (ARCH-07) en cada servicio, **cada 30 minutos** (configurable; `-` lo apaga), lee los Pixels `pixel_meta` en uso por landings **aprobadas** (aprobada falta comprobar o publicada) de campañas no terminadas, con el token de
     su integración (`secreto_ref`). Una persona puede pedir «Actualizar ahora» sobre los Pixels de su campaña. Tiempos de espera a Meta: 3 s para conectar y 15 s por respuesta (`cliente_http`).
   - **Sin dos lecturas a la vez del mismo Pixel con varios servicios levantados:** cada lectura **toma el cerrojo con una sola sentencia** (`UPDATE recursos SET leyendo_hasta = now() + 5 min WHERE id = … AND (leyendo_hasta IS NULL OR leyendo_hasta < now()) RETURNING`);
     quien no obtiene la fila **descarta** su lectura; al terminar, bien o mal, libera el cerrojo; si el servicio se cae, vence solo a los 5 minutos. No se mantiene ninguna conexión ni transacción abierta mientras se espera a Meta (ARCH-06). Además, la lectura **periódica** salta un Pixel
     leído hace menos de la mitad del intervalo (15 minutos), para que dos servicios no lean el mismo Pixel uno detrás del otro, y la **manual** no relee uno leído hace menos de **60 segundos** (por el mayor `leido_en`).
   - **Qué lee y hasta dónde:** en la primera lectura, **los 7 días** que Meta permite (el tope); después, **desde la última hora leída menos 3 horas**, porque Meta corrige las horas recientes, sin pasar nunca de los 7 días. Solo guarda los eventos `Etapa_*`, `PageView` y `Lead`; una hora releída con otro conteo se
     **actualiza** (`INSERT … ON CONFLICT (empresa_id, pixel_recurso_id, evento, hora) DO UPDATE`). La lista de Pixels de la cuenta (para registrarlos) se pide a Meta con una caché en memoria de 5 minutos.
   - **Comprobación 2 del paso 6:** si `pixel_conteos` ya tiene «Entró» después de aprobar, el mismo trabajo pone `meta_visto_en` (con `meta_visto_por` nulo).
   - **Fallos:** se guarda solo el motivo resumido en la auditoría de `anuncios` cuando cambia el resultado; nunca la respuesta de Meta ni el token. Todo contra la Graph API simulada en local.
9. **Sin chatbot:** la 024 **no depende** de `/v1/bot`, de `client_id`, del estado «bot» de una conversación ni de las calificaciones (la otra sesión los está quitando de `main`). La confirmación por
    WhatsApp es solo `EncolarPlantilla::encolar`: el mensaje **queda en cola y no sale** hasta que se conecte WhatsApp; el E2E comprueba únicamente que se encoló, una vez.
10. **Purga:** la hace el mismo trabajador: avisos procesados y eventos de salida enviados a los 90 días (el número lo confirma el dueño: pregunta 23).

## 11. Lo que se consume y lo que se pide a otras sesiones
| API | De quién | Estado | Qué pasa mientras |
|---|---|---|---|
| `seguimiento_api::RegistrarDesdeLanding` | seguimiento | **firma real** en `feature/registro-landing`, commit `bb19809` (spec 027, todavía en revisión): ver `spec.md` «Reparto». `RegistroLanding.completo`, `via: ViaLead`, `calificado` y `puntaje` opcionales (nulos en un parcial), `respuestas` con `valores: Vec<String>` (la opción múltiple), `consentimiento` con `cubre` de `kernel`; `ResultadoRegistro::quedo_completo()`; `ErrorRegistro` = `SinConsentimiento`, `DatoInvalido { campo }`, `EmpresaNoDisponible`, `IdExternoDeOtroRegistro` y `Almacen` | se usa la firma real (o su doble idéntico mientras no esté en `main`) |
| La **vía** del lead (`landing` o `formulario_meta`) en `RegistroLanding`, o una operación hermana | seguimiento | **por pedir** | Lead Ads usa el doble |
| El tipo de `respuestas` y cómo se guarda una opción múltiple en `lead_respuestas` | seguimiento | **por acordar** | se asume `Vec<(PreguntaId, String)>` |
| `PreguntaId` (y `CampanaId`) en `kernel` con `id!` | kernel (compartido) | **por pedir** | se avisa antes de tocar |
| Interesados | seguimiento: **sin API y sin tablas nuevas** (los resuelve con contactos, consentimientos, leads, oportunidades y mensajes, y el evento sale de `leads.campana_id` y `campanas.producto_id`), cuando campañas y eventos estén en `main` | **no se depende de ellos** | quien deja sus datos y no termina es un lead con `completo = false` (sección 9) |
| `conversaciones_api::EncolarPlantilla` | chats | acordada | doble de prueba |
| Inscripción de eventos y `REGISTRO_CERRADO` | agente principal (spec 020) | **por acordar** la firma | doble de prueba |
| Una consulta de eventos para el embudo (inscritos, confirmados, asistentes por lote de contactos) | agente principal | **por pedir** | el embudo muestra registros y etapas, sin lo de eventos |
| `campanas_api::{nombres, ConsultaCampanas, RegistrarAtribucion, ValidarPrueba}` | **esta spec** | se ofrece | — |
| `archivos`: tipos `application/zip` y `text/html`, tope de bytes | **esta spec (T0)**: el módulo es del dueño | se escribe en T0 | — |
| `render`: `POST /pagina/capturar` y `/pagina/sondear` | spec aparte de `render` | si la pregunta 3 es (a) | navegador falso |
| `ia`: `ia_trabajos.campana_id`, `publicacion_id` nulo y el `CHECK` de uno de los dos | **esta spec (T0)**: el módulo es del dueño | se escribe sobre `fix/claves-foraneas-46` | — |
| **Pedidos a seguimiento (2026-12-17):** `utm_term` ya entró a `OrigenLanding` y corrigen el comentario de `IdExternoDeOtroRegistro`; además, **marca archivada: se acepta y se guarda el lead** (solo se rechaza una marca inexistente o de otra empresa) y **si ya hay una oportunidad abierta de esa marca, seguimiento deja una nota en su historial dentro de `registrar()`** | seguimiento | **hecho de su lado** | el receptor no hace nada por su cuenta |
| `kernel::consentimiento` (`FinalidadConsentimiento`, `CanalConsentimiento`, `CoberturaConsentimiento`) | seguimiento y contactos (ya en `feature/registro-landing`) | **los usa la 024**, no tipos propios | — |
| `conversaciones_api::empresa_del_canal(plataforma, id_externo) -> Result<Option<(EmpresaId, CanalId)>, ErrorAlmacen>` | chats | **acordada** | se llama solo después de comprobar la firma; doble de prueba |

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
ampliado y `ffmpeg` si hace falta) y `AGENTS.md` (tabla «Piezas que ya existen»). Cambios en `ia` (del dueño, **los hace la T0 de esta spec**): `ia_trabajos.campana_id`, `publicacion_id` nulo y el `CHECK` de uno de los dos (§4.3), sobre `fix/claves-foraneas-46`. Cambios en `archivos` (del dueño, **los hace la T0**): los tipos `application/zip` y `text/html` y el tope de bytes. Cambios que se piden a chats: la clave foránea de `canales.integracion_id` y `cuenta_anuncios_id` hacia las tablas de `anuncios`, y `empresa_del_canal` (§4.8). Piezas de otras sesiones: la API de seguimiento y sus claves
foráneas, `contactos`, chats, eventos y ventas (spec 020), `archivos` (tipos) y `render`. **No se toca ninguna tabla ajena.**

## 14. Auditoría (acción · entidad · `entidad_id`)
| Comando | Cambios guardados |
|---|---|
| `crear` · `campana` · `editar` · `campana` | marca, producto, cuenta, estado; campos cambiados (nunca la frase ni el texto de la landing completos: solo cuáles) |
| `editar_landing` · `campana` | modo de registro, cantidad de preguntas, versión del cuestionario |
| `completar_paso` · `campana` | el paso; `aprobar` con la versión; `comprobar` con la clave |
| `publicar` · `terminar` · `campana` | estado antes y después |
| `subir_version` · `aprobar_version` · `descartar_hallazgo` · `campana` | número, huella, tipo; motivo del descarte |
| `pedir_generacion` · `cancelar_generacion` · `aprobar_foto_ia` | campaña y trabajo; quién aprobó (en `generador.auditoria`) |
| `prueba_recibida` · `campana` | dominio desde el que llegó (sin nombre, teléfono ni correo) |
| `registrar` · `cambiar_estado` · `cuenta_anuncios` | plataforma y estado; **nunca** `secreto_ref` |
| `lectura_pixel` · `recurso` (actor `sistema`) | resultado (`ok` o el motivo resumido), solo cuando cambia |
Lo que llega por la landing o Meta deja la auditoría de seguimiento (actor `sistema`); `webhooks_recibidos` y `eventos_salida` son sus propios registros. El actor de cada comando con sesión es un `usuarios.usuarios (id)`.
La marca de prueba inválida deja `registro_con_marca_invalida`. No se guardan nombres, teléfonos, textos de formularios ni tokens.

## 15. Pruebas (los cinco tipos, `arquitectura.md` §7)
- **Unitarias:** dominio (estado de la campaña, orden de los pasos, qué falta para publicar, código, cuestionario con descalificación y puntos, `calificar` con
  los casos de `cuestionario.ts`, normalización del teléfono, detectores de fechas, formulario, campos y día de campaña, cada control de la revisión, embudo
  y disparadores, ajustes de CSS, rutas permitidas del arnés, firma bien y mal formada) y casos de uso con **dobles de los puertos** (modelo falso, navegador
  falso, seguimiento, eventos y chats falsos; permisos, `version`, suspendida, tope de pedidos, procesador con Meta caído).
- **Integración** (PostgreSQL 18): RLS de cada tabla, rota a propósito; `GRANT` (42501); índices globales con solo identificadores; idempotencia de avisos y de
  registros con pedidos a la vez; orden de los pasos con dos pedidos a la vez (`SELECT … FOR UPDATE` de la landing); transacción única de la cola de
  eventos de salida con el aviso de la landing; purga; zip en `archivos` y vuelta a leerlo; **dos servicios que leen el mismo Pixel a la vez (la segunda lectura se descarta, y el cerrojo vence si el primero se cae)**; la primera lectura de 7 días y la relectura de 3 horas; `pixel_conteos` sin datos de personas, único por su clave y con clave foránea al recurso; un archivo que no es un tipo permitido.
- **Aceptación:** `// Aceptación: 024-A#` en cada escenario de la spec.
- **E2E:** sección «Landing de punta a punta» de `scripts/e2e.sh` con el servicio real, Keycloak y PostgreSQL reales, y los servicios falsos locales (Meta, modelo
  de texto, puente de imágenes, navegador/`render`): crear una campaña y su cuestionario → **generar** → **revisar** → completar los **seis pasos** con la marca
  de prueba → publicar → registrarse por la landing (calificado y no calificado) → comprobar que el lead **llegó a seguimiento** con su campaña y que la
  Conversions API falsa recibió el evento con los mismos `event_ids`; un aviso `leadgen` firmado (y otro con firma mala). Sin red externa ni secretos reales.
- **Seguridad** (demostradas fallando: se rompe, se mira que falle y se restaura): **las cinco de 4.8** (sin código fijado no se ve nada; con el código de otra campaña no se ve esta; una no publicada no se ve; nunca se listan varias; `empresa_del_canal` solo después de la firma); la carrera de publicar y editar una pregunta; un envío sin casilla que no se guarda; el contenido de `eventos_salida` sin datos personales una vez terminado; `CHECK` del descarte de un hallazgo y hallazgo del formulario que no se descarta; una pregunta con respuestas que no se edita en su sitio; firma ausente, ajena y con un byte cambiado; verify token malo; 404 uniforme;
  entradas hostiles; zip con `..` y que se infla; SSRF en una URL de referencia; empresa suspendida; ids de otra empresa; datos personales y secretos fuera de
  las trazas y de `eventos_salida` una vez enviado; `cargo audit` y `cargo deny` con los crates nuevos.
- `apps/api/tests/sentencias.rs` mide cada ruta nueva; los `GET` no escriben; el `POST` público tiene su tope (el número del registro completo se acuerda con la
  sesión «crm backend», porque lo hace seguimiento).

## 16. Orden y bloques (pregunta 9)
Depende de la fase 5 en `main`. Cada bloque se aprueba y se prueba solo; hasta 3 implementadores a la vez, con `pesado.sh`.
- **B1 Campañas y registro:** `anuncios` (cuentas y Pixel de la cuenta), `campanas` (campañas, landing, cuestionario, pasos, marca de prueba firmada, página vigente y aprobada, servir, medición y
  embudo), `captacion` (receptor único y tope). Con una página subida a mano y un navegador falso.
- **B2 Generador núcleo:** `recursos` (datos de marca), kit en plantillas, medios, arnés de diseño, revisión y empaquetado en `archivos`. Con el modelo falso.
- **B3 Meta simulado:** `webhooks`, Lead Ads, Conversions API y lectura del Pixel.
- **B4 Lo grande del generador:** QA visual, referencias y molde, fotos con IA, ajustes del editor y cuestionario propuesto por IA.
- **B5 Subida de Systeme.io:** detectores, revisión con IA, montaje con `lol_html`, mapeo y HTML final.
- **Cierre:** E2E completo, registros, PR.

## 16b. Diseño visual: se porta tal como está (R40; dueño, 2026-12-17)
- **Qué se porta sin cambiar cómo se ve:** los 21 componentes del kit, `marca.css`, el `tema.css` de cada evento, las fuentes, el espaciado, los colores, los estados de cada control y las pantallas de origen (la consola del CRM, el panel del
  generador y su editor visual, que se hacen en el frontend con la API de esta spec: **fuera del backend**, pero con la misma regla).
- **Prueba de paridad (aceptación visual, A65 y A66):** el navegador (`render` ampliado) captura la landing de ejemplo portada y su original compilada, a 390 y 1440 px; se comparan con `image` (aprobado) y un umbral configurable. Las diferencias
  aprobadas por el dueño se declaran en la prueba; cualquier otra la hace fallar.
- **Cambios visibles ya conocidos, a mostrarle al dueño antes de darlos por hechos** (cada uno es un paso de aprobación en su tarea): (1) casilla de consentimiento en el primer paso, con su texto desde la landing (T8); (2) una sola entrada por landing (T3 y T8). Elegir los ponentes de cada landing **no cambia** (se conserva).
- **Riesgos de este plan contra la regla:** quitar Tailwind y reemplazar Astro por el renderizador propio podrían mover píxeles; las imágenes pasan por `image` y `ffmpeg` (mismo lado máximo y calidad 82 que `sharp`); si la paridad falla,
  se corrige el renderizador, no el diseño.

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
