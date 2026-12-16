# 024 · Plan técnico: campañas, landings y leads de anuncios

**Estado:** BORRADOR por aprobar (el dueño lo aprueba en un artifact antes de escribir código). Se escribe sobre la
recomendada de cada pregunta de `spec.md`; si el dueño elige otra opción, cambia solo la sección que se indica.
Mandan `arquitectura.md` (hexagonal, ARCH-01 a ARCH-08, §7 SOLID, §8 CQRS ligero), `no-inventar.md` y `stack-tecnologico.md`.
**Crates nuevos: solo los de la pregunta 2** (`hmac`, `sha2` y `hex`, ya en `Cargo.lock`). Todo lo demás es `axum`, `sqlx`, `serde`,
`serde_json`, `time`, `uuid`, `thiserror`, `tracing` y `tokio`, ya aprobados.

## 1. Fuentes
- Diseño: `docs/bd/modelo.txt` y `bd.sql` (líneas en `spec.md`); la spec 018 (`specs/018-seguimiento/`) y su migración
  `0001_seguimiento.sql` para `leads`; la spec 020 (`ventas` y `eventos`, rama `feature/fase-5-plan`) para productos y fechas.
- Frontend: `../crm-prototipo/src/modulos/contenido/{campanas,estado-campanas,cuentas-anuncios,tipos}.ts` y los componentes de
  la landing; `src/modulos/seguimiento/{tipos,consultas}.ts`.
- n8n (solo lectura): WF-20, WF-26, WF-27, WF-28 y WF-13A (`scripts/build_workflows.py`).
- Documentación oficial de Meta (webhooks y `leadgen`) y de `hmac` 0.13.0 / `digest` 0.11.3 (`Mac::verify_slice`). Lo que no se
  pudo confirmar (el objeto de origen del anuncio de WhatsApp y la llamada que trae los datos del lead) **se lee en la referencia
  oficial de Meta antes de la tarea que lo usa**; el plan no escribe nombres de campos de Meta que no se hayan visto.

## 2. Módulos y crates (pregunta 19: los cuatro)
Cada uno con la forma de `contactos` y `seguimiento`; los que no tienen consultas propias omiten `inbound` o `api`.

| Módulo (esquema) | Responsabilidad | Tablas | Depende de (solo por su `api`) |
|---|---|---|---|
| `anuncios` (`anuncios`) | cuentas que anuncian y su autorización; ubicar la empresa de un `page_id` o cuenta externa | `integraciones`, `cuentas_anuncios`, `cuentas_externas` (índice global, pregunta 3), `auditoria` | `empresas-api` |
| `campanas` (`campanas`) | campañas, landing, pasos, preguntas, formularios de Meta ligados y el índice público de códigos | `campanas`, `landings`, `landing_pasos`, `formulario_preguntas`, `campana_formularios_meta` (pregunta 12), `codigos_publicos` (índice global, pregunta 3), `auditoria` | `empresas-api` (marca), `anuncios-api` (cuenta conectada), productos y fechas de la spec 020 por su API |
| `webhooks` (`webhooks`) | receptor común: verificar, guardar una sola vez, despachar y purgar | `webhooks_recibidos` (global), `webhooks_reintentos` si hace falta | `kernel` y `plataforma` |
| `captacion` (`captacion`) | lo público (landing y registro), el procesador de avisos de Meta y el anti-spam | `topes_de_registro` (conteo por campaña y ventana) | `campanas-api`, `anuncios-api`, `seguimiento-api`, `webhooks-api`, `contactos-api` (consentimiento) |

Crates por módulo: `*-api` (contratos que usan otros), `*-domain`, `*-application`, `*-inbound`, `*-outbound`. `webhooks-api`
define el puerto que implementa quien procesa un proveedor (`ProcesadorDeAvisos`, sección 5).

**Sin ciclos** (lo comprueba `architecture-tests`, A29): `captacion → campanas-api, anuncios-api, seguimiento-api, webhooks-api`;
`campanas → anuncios-api`; `seguimiento → campanas-api` (solo para nombrar la campaña de un lead); `seguimiento` **no** depende
de `captacion`. La landing pública vive en `captacion` y no en `campanas` justamente para que `campanas ↔ seguimiento` no
formen un ciclo.

Orden de migración en `apps/api`: `empresas`, `usuarios`, `identidad`, `notificaciones`, `contactos`, `seguimiento`, `anuncios`,
`campanas`, `webhooks`, `captacion` (y, si la pregunta 1 es (a), después de `ventas` y `eventos`). Cuando existan, migraciones
nuevas de `seguimiento` (claves foráneas de `campana_id`, `canal_id` y `pregunta_id`) y de `publicaciones` (`campana_id`) las
escriben quienes llevan esos módulos (sección 9).

## 3. Base de datos
Todas con `ENABLE` y `FORCE ROW LEVEL SECURITY` y la política `por_empresa` (`empresa_id = NULLIF(current_setting('app.empresa_id',
true), '')::uuid`), como `usuarios`, `contactos` y `seguimiento`. `crm_app`: `SELECT, INSERT, UPDATE` donde hace falta; nadie
borra, salvo la purga de `webhooks_recibidos` (sección 5). La auditoría es la forma común (spec 013).

**`anuncios`** (`0001_anuncios.sql`)
- `integraciones` y `cuentas_anuncios`: columnas de `bd.sql:112-139`. `secreto_ref` apunta al secreto; **ninguna ruta lo
  devuelve**. `conectada_por` es el id de la persona (como `seguimiento`: va sin clave foránea, porque admin-plataforma puede
  actuar sin membresía). La clave foránea de `cuentas_anuncios.integracion_id` es compuesta con `empresa_id`.
- Diferencia con el diseño: `UNIQUE (plataforma, id_externo)` global en `cuentas_anuncios` (`bd.sql:128-139`) se cambia por
  `UNIQUE (empresa_id, plataforma, id_externo)`, y el ruteo global lo hace `cuentas_externas`.
- **`cuentas_externas`** (se suma al diseño, pregunta 3): `plataforma`, `id_externo` (por ejemplo el `page_id`), `empresa_id`;
  clave `(plataforma, id_externo)`; **sin seguridad por fila** y con solo esas tres columnas. `crm_app`: `SELECT, INSERT, DELETE`
  solo aquí (si una cuenta se desconecta, su fila sale). Se llena en la misma transacción que la cuenta.

**`campanas`** (`0001_campanas.sql`)
- `campanas`, `landings`, `landing_pasos` y `formulario_preguntas` con las columnas de `bd.sql:430-477`, más lo que pide la
  arquitectura: `version integer` y `actualizado_en` en `campanas` (editar sin pisar). `codigo` es `UNIQUE` global como en el
  diseño (el enlace lo lleva solo).
- `producto_id` y `fecha_evento_id`: clave foránea compuesta `(empresa_id, …)` a `ventas.productos` y `eventos.fechas_evento`
  si la pregunta 1 es (a); sin clave foránea si es (b), con una migración que la agrega cuando lleguen. `cuenta_anuncios_id`:
  clave foránea compuesta a `anuncios.cuentas_anuncios`. `creado_por` y `completado_por` son ids de persona, sin clave foránea.
- `CHECK`s que se suman (no cambian la forma): `termina_en >= inicia_en`; `codigo ~ '^[0-9a-hjkmnp-tv-z]{8}$'` (el alfabeto de
  WF-27, por confirmar); `char_length(frase) BETWEEN 1 AND 200`; titular y descripción con tope de largo; `orden` entre 1 y el
  tope de preguntas; `paso` según la lista de seis.
- **`formulario_preguntas.opciones text[]`** (se suma al diseño, pregunta 9): solo si `tipo = 'opcion'`
  (`CHECK ((tipo = 'opcion') = (opciones IS NOT NULL))`).
- **`campana_formularios_meta`** (se suma, pregunta 12): `empresa_id`, `campana_id`, `form_id`, `page_id`; clave
  `(empresa_id, form_id)`; la lee `captacion` por la API de campañas para atribuir un `leadgen`.
- **`codigos_publicos`** (se suma, pregunta 3): `codigo` (clave), `empresa_id`, `campana_id`; sin seguridad por fila; se inserta al
  publicar y se borra al terminar, en la misma transacción.
- Reglas que la base hace cumplir y se prueban rotas a propósito: una landing por campaña; un paso una sola vez; el orden de los
  pasos lo cumple el dominio dentro de la transacción (`SELECT … FOR UPDATE` de la landing) y una prueba lo ejerce con dos pedidos
  a la vez; una campaña publicada no se edita (el `UPDATE` lleva `WHERE estado = 'borrador' AND version = $v`).

**`webhooks`** (`0001_webhooks.sql`)
- `webhooks_recibidos`: columnas de `bd.sql:829-838`, `UNIQUE (proveedor, id_externo)`; **sin seguridad por fila** (es global en el
  diseño); `empresa_id` nulo hasta saberlo, clave foránea a `empresas`. Se suma `intentos smallint`, `proximo_intento_en` (para el
  reintento con espera creciente) y `tipo text` (por ejemplo `leadgen`), con topes de largo. `crm_app`: `SELECT, INSERT, UPDATE`
  y `DELETE` (para la purga); ninguna ruta HTTP la lee. Índice parcial de pendientes `(proximo_intento_en) WHERE procesado_en IS NULL`.
- La copia exacta (`contenido jsonb`) se guarda solo de avisos con firma válida. Tope de tamaño del cuerpo (por configuración).

**`captacion`** (`0001_captacion.sql`)
- `topes_de_registro`: `empresa_id`, `campana_id`, `ventana` (minuto), `cantidad`; clave `(empresa_id, campana_id, ventana)`;
  seguridad por fila; la ventana se incrementa con un `INSERT … ON CONFLICT DO UPDATE` y se limpia con el trabajador de purga.

**Permisos** (sección 8): migración `0010+` de `usuarios` (el número siguiente libre al abrir la tarea; las de contactos,
seguimiento y chats ya usan 0007 a 0009).

## 4. Rutas
**Con sesión** (`/v1/empresas/{e}/…`, `exigir_sesion`, `Actor` y 404 para lo ajeno; CQRS: los `GET` son consultas, el resto
comandos). Errores: 422 `dato_invalido` (con `campo`), 409 `conflicto_version`, `campana_publicada`, `paso_fuera_de_orden`,
`falta_para_publicar` (con `motivo`) y `empresa_suspendida`, 404 `no_existe`, 403 `sin_permiso`, 401 `no_autenticado`, 503.

| Ruta | Permiso | Caso de uso |
|---|---|---|
| `GET campanas?estado&marca_id&cuenta_id&buscar&cursor&limite` | `campanas:ver` | listado con avance (pasos hechos de 7), acción pendiente y, si hay `ResumenDeLeadsPorCampana`, sus leads |
| `GET campanas/{c}` | `campanas:ver` | ficha: datos, landing, pasos, preguntas, formularios de Meta, `enlace` (`/l/{codigo}?cuenta=…`) y qué falta para publicar |
| `POST campanas` | `campanas:manejar` | crear (nombre, `producto_id`, `fecha_evento_id?`, `cuenta_anuncios_id`, frase, fechas) |
| `PATCH campanas/{c}` | `campanas:manejar` | editar con `version`; solo en borrador |
| `PUT campanas/{c}/landing` | `campanas:manejar` | titular, descripción, `registro`, preguntas y formularios de Meta, con `version` |
| `POST campanas/{c}/pasos/{paso}` | `campanas:manejar` | completar el paso que toca |
| `POST campanas/{c}/publicar` | `campanas:publicar` | publicar (409 `falta_para_publicar`) |
| `POST campanas/{c}/terminar` | `campanas:publicar` | terminar |
| `GET anuncios/cuentas` | `anuncios:ver` | cuentas con su estado, sin `secreto_ref` |
| `POST anuncios/cuentas` | `anuncios:manejar` | registrar (plataforma, nombre, `id_externo`, referencia del secreto) |
| `PATCH anuncios/cuentas/{a}` | `anuncios:manejar` | conectada o desconectada, con `version` |

**Públicas, sin sesión** (en `captacion`; se montan **fuera** de la capa `exigir_sesion`, con `con_capas` de `plataforma`: id de
pedido, tiempo máximo, tope de cuerpo, y `con_cors` con los orígenes de la landing de `config`):

| Ruta | Qué hace |
|---|---|
| `GET /publico/campanas/{codigo}` | landing publicada: titular, descripción, `registro`, preguntas y datos públicos del evento; 404 uniforme (R7) |
| `POST /publico/campanas/{codigo}/registros` | registro: `{nombre, telefono, respuestas?, c?, utm?, trampa?}`; 202 con cuerpo fijo; 422, 413, 429 |
| `GET /webhooks/meta` | verificación de Meta: devuelve `hub.challenge` solo con `hub.mode=subscribe` y el `hub.verify_token` esperado |
| `POST /webhooks/meta` | aviso firmado: verifica `X-Hub-Signature-256`, guarda una vez y responde 200 |

Las públicas **no** devuelven ids internos, nombres de empresa ni mensajes de error de la base; el cuerpo de un 404 y de un 202 es
siempre el mismo.

## 5. Receptor de webhooks (módulo `webhooks`)
Una sola puerta por proveedor; Meta manda un único webhook por aplicación y lo usan varios (lo que decide la pregunta 13).

1. **Verificación del `GET`:** compara `hub.verify_token` con `config::Config::meta_verify_token` en tiempo constante y responde el
   `hub.challenge` (solo si es un entero corto, para no reflejar texto del atacante).
2. **Firma del `POST`:** se lee el cuerpo **crudo** (extractor `Bytes`, con tope), se calcula HMAC-SHA-256 con el App Secret
   (`config`) y se compara con `Mac::verify_slice` de `digest` 0.11.3 (tiempo constante; la documentación oficial está en
   https://docs.rs/hmac/0.13.0 y la fuente en `~/.cargo/registry/src/*/digest-0.11.3/src/mac.rs:58`). La cabecera debe ser
   `sha256=` + 64 caracteres hexadecimales; todo lo demás es 401 sin tocar la base. **Nada de criptografía a mano**; el
   hexadecimal se decodifica con `hex` (pregunta 2). El secreto y la firma nunca van a las trazas.
3. **Guardar una sola vez:** el cuerpo se parte en avisos (cada cambio de cada entrada es uno); cada uno recibe su `id_externo`
   (`leadgen_id` en un `leadgen`; el id del mensaje en WhatsApp; si el aviso no trae uno conocido, un hash del contenido, en el
   dominio) y se inserta con `INSERT … ON CONFLICT (proveedor, id_externo) DO NOTHING`. Repetido = 200 sin reprocesar (R11).
   Todo en **una** transacción corta (ARCH-06) y sin llamar a Meta mientras está abierta.
4. **Ubicar la empresa:** `anuncios-api::ConsultaCuentasExternas::empresa_de(plataforma, id_externo)` (el `page_id`) y se pone
   en `empresa_id`; si no se sabe, queda vacía y el aviso termina en error `sin_empresa`.
5. **Despachar y procesar fuera del pedido:** un trabajador supervisado (patrón de `notificaciones-inbound` y
   `trabajador_publicaciones`: acotado con semáforo, cancelable, apagado ordenado) toma los pendientes con
   `FOR UPDATE SKIP LOCKED` y llama a quien registró el proveedor (`ProcesadorDeAvisos` de `webhooks-api`: `procesar(aviso)`).
   `captacion` implementa el de Meta para `leadgen` y para el origen del anuncio de WhatsApp (pregunta 13); Chats registraría
   el suyo para los mensajes. Éxito = `procesado_en`; fallo = `error` corto sin datos personales, `intentos + 1` y
   `proximo_intento_en` con espera creciente hasta un tope de intentos (configuración); una empresa suspendida = error
   `empresa_suspendida` sin reintento.
6. **Purga:** una tarea del mismo trabajador borra los avisos procesados con más de N días (pregunta 18, propuesta 90) y los
   conteos viejos de `topes_de_registro`.
7. **`leadgen`:** el procesador toma `leadgen_id`, `page_id` y `form_id`; busca la campaña por `(empresa_id, form_id)` en
   `campanas-api` (sin campaña = «sin atribuir»); pide los datos de la persona a la Graph API con el token de la integración
   (`secreto_ref`, leído por `anuncios-api`) usando `plataforma::cliente_http::ClienteHttp`, a la que se le suma `get_json` con
   el mismo tiempo máximo, tope a la vez y tope de bytes (pieza compartida: se avisa, sección 9); y llama a
   `RegistrarLeadDeAnuncio`. **La ruta y los campos de esa llamada se leen en «Lead Ads Retrieval» antes de escribirla**; el
   plan no los fija.
8. **Cuanto toca a Meta real:** la Graph API se **simula** en las pruebas (servicio falso de `axum` en `apps/api/tests/comun`) y
   en `e2e.sh` (ejemplo `servicios_falsos`, como hizo la spec 012 en `modules/ia/outbound/examples/servicios_falsos.rs`); la URL
   base de Meta viene de `config`, así que el servicio real y el falso solo difieren en ese valor.

## 6. Landing pública y anti-spam (módulo `captacion`)
- **`GET`:** busca el `codigo` en `campanas.codigos_publicos` (global); si está, fija la empresa en una transacción de solo
  lectura y lee la landing por `campanas-api::ConsultaCampanas::landing_publica(empresa, codigo)`, que devuelve la vista pública
  mínima. Cualquier fallo (no existe, borrador, terminada, empresa suspendida) = el mismo 404.
- **`POST` (orden fijo, lo barato primero):** tope de cuerpo (capa de `plataforma`) → semáforo de pedidos a la vez → campo trampa
  (si viene lleno: 202 sin crear nada) → validación (nombre con tope, teléfono E.164 por `contactos-domain`, respuestas contra las
  preguntas de la campaña) → tope por campaña y ventana (`topes_de_registro`, con `Retry-After` en el 429) → `RegistrarLeadDeAnuncio`
  con origen `landing`. El `id_externo` del lead de landing es un id determinista de **(campaña, teléfono, día de la empresa)**,
  así un reintento del mismo navegador no duplica (R8); un segundo envío otro día entra a la oportunidad abierta por D8.
- **Respuesta fija:** 202 con el mismo cuerpo exista o no la persona (no revela si ya está registrada).
- **Consentimiento (pregunta 8):** si el dueño elige (a), `captacion` llama a `contactos-api::RegistrarConsentimiento` después de
  crear el lead; si falla, el lead no se pierde y el reintento lo vuelve a intentar (idempotente).
- **Números iniciales** (por configuración, a confirmar con la pregunta 4): cuerpo 16 KB, 5 pedidos simultáneos por campaña, 60
  registros por minuto por campaña.
- **Qué NO hace:** no genera la página (la dibuja Next.js con la vista pública), no usa cookies ni identifica por IP, y no
  registra teléfonos ni nombres en las trazas.

## 7. API que se le pide a seguimiento (sin escribir en sus tablas)
La escribe la sesión «crm backend» en `modules/seguimiento/api` (junto a `RegistrarInteraccionDelBot`), igual que
`BuscarOCrearContacto` en contactos: la conecta `apps/api`, **no recibe actor** (quien llama ya decidió el permiso o el
origen), no pasa por `seguimiento:manejar` y deja su auditoría con actor `sistema`. Tipos de id nuevos en `kernel` con `id!`:
`CampanaId`, `LeadId`, `PreguntaId` y `CanalId` (shared: se avisa).

```rust
/// Un lead que llega de un anuncio o de una landing.
pub struct LeadDeAnuncio {
    pub empresa: EmpresaId,
    pub origen: OrigenDeLead,                  // Landing | FormularioMeta | ClicWhatsapp
    pub id_externo: Option<String>,            // idempotencia: (empresa, origen, id_externo) es único
    pub contacto: ContactoDelLead,             // teléfono E.164 y/o id de WhatsApp, nombre, correo
    pub marca: MarcaId,                        // sale de la campaña (o del producto)
    pub producto: Option<ProductoId>,
    pub campana: Option<CampanaId>,
    pub publicacion: Option<PublicacionId>,    // pregunta 14
    pub canal: Option<CanalId>,
    pub respuestas: Vec<(PreguntaId, String)>, // cuestionario: una fila por pregunta
    pub datos_originales: Option<serde_json::Value>, // la foto de lo recibido
    pub recibido_en: OffsetDateTime,
}
pub struct LeadRegistrado {
    pub lead: LeadId, pub oportunidad: OportunidadId, pub contacto: ContactoId,
    /// Falso si ya estaba (mismo `id_externo`) o si se ligó a la oportunidad abierta de ese contacto y marca.
    pub lead_nuevo: bool, pub oportunidad_nueva: bool,
}
pub enum ErrorRegistrarLead { SinContacto, TelefonoInvalido, RespuestaInvalida, EmpresaNoExiste, EmpresaSuspendida,
                              Almacen(ErrorAlmacen) }

pub trait RegistrarLeadDeAnuncio: Send + Sync {
    fn registrar_lead_de_anuncio(&self, lead: LeadDeAnuncio)
        -> impl Future<Output = Result<LeadRegistrado, ErrorRegistrarLead>> + Send;
}
```
Comportamiento exigido (se prueba en seguimiento, 024-A9 a A11):
- **Una transacción de seguimiento:** contacto (por `contactos-api::BuscarOCrearContacto`, o por el id de WhatsApp si el número no
  viene: pedido nuevo a contactos, pregunta 13), lead, respuestas, oportunidad en `nuevo` con su historial y su cadencia, y la
  auditoría. Mismo `id_externo` dos veces, también a la vez = el mismo `LeadRegistrado`, con `lead_nuevo = false`.
- **D8 sin 409:** si el contacto ya tiene una oportunidad abierta en esa marca, el lead se liga a ella (`lead_id` queda en la
  primera; el nuevo lead se guarda y se anota en su línea de tiempo) y `oportunidad_nueva = false`.
- **Sin asesor** (pregunta 11) y con el origen que llegó.
- Valida la marca y la campaña contra la empresa; una campaña de otra empresa es `RespuestaInvalida`/404, nunca se mezcla.

Dos pedidos más a seguimiento y a otros módulos (todos de lectura, por lotes de hasta 200, sin actor):
- `seguimiento-api::ResumenDeLeadsPorCampana::resumen(empresa, &[CampanaId]) -> Vec<{campana, leads, por_origen}>` (pregunta 15).
- `campanas-api::ConsultaCampanas::nombres(empresa, &[CampanaId]) -> Vec<{id, nombre}>` (la ofrece **este** módulo; la usa
  seguimiento para mostrar el nombre en la bandeja y en la ficha, 024-A24). Cambio en `seguimiento-outbound` (un adaptador nuevo y
  el campo `campana` de la vista), que es de la sesión «crm backend».
- `contactos-api::RegistrarConsentimiento` y `BuscarOCrearContactoPorWhatsapp` (preguntas 8 y 13).
- `publicaciones-api::ConsultaPublicaciones::por_codigo` (pregunta 14, solo si el dueño la quiere en esta spec).

## 8. Permisos nuevos (al final de `kernel::Permiso`)
Después del último fusionado de cada rama (hoy `seguimiento:ver_todo`; chats trae `chats:*` y la spec 020 propone otros): **se
avisa a la sesión «crm backend»** y se escribe tras el último que esté en `main` al abrir la tarea T0. Con la recomendada de la
pregunta 5:

| Código | Descripción | Roles base |
|---|---|---|
| `campanas:ver` | Ver las campañas, sus landings y sus pasos | Gerencia, Marketing, Coordinación, Administrador |
| `campanas:manejar` | Crear y editar campañas, su landing y sus pasos | Coordinación, Administrador |
| `campanas:publicar` | Publicar y terminar campañas | Coordinación, Administrador |
| `anuncios:ver` | Ver las cuentas que anuncian y su estado | Gerencia, Coordinación, Administrador |
| `anuncios:manejar` | Registrar y cambiar las cuentas que anuncian | Administrador |

Se suman al catálogo de `usuarios.permisos` (una prueba lo compara con el enum) y a los roles base de las empresas que ya existen
con una migración de `usuarios` (la escribe quien lleva ese módulo; T0 la pide). Las rutas públicas y los webhooks **no usan
permisos**: se protegen por firma, tope y 404 uniforme.

## 9. Coordinación y archivos compartidos (se avisa antes de tocar)
`Cargo.toml` y `Cargo.lock` (cuatro módulos y `hmac`, `sha2`, `hex` como dependencia directa), `shared/kernel` (ids y
permisos), `platform` (`config`: App Secret, verify token, URL base de Meta, orígenes de la landing, topes; `cliente_http`:
`get_json`), `apps/api` (composición, trabajador, rutas públicas fuera de `exigir_sesion`), `architecture-tests`
(`MODULOS_CQRS` y dependencias), `docs/api/openapi.json`, `scripts/e2e.sh` y `AGENTS.md` (tabla «Piezas que ya existen»).
Piezas de otras sesiones: la API de seguimiento y sus claves foráneas, `contactos-api` (consentimiento y WhatsApp), el
procesador de mensajes de WhatsApp (Chats), `publicaciones-api` y las claves foráneas de `publicaciones.campana_id`. **No** se
toca ninguna tabla ajena.

## 10. Auditoría (acción · entidad · `entidad_id`)
| Comando | Cambios guardados |
|---|---|
| `crear` · `campana` | marca, producto, cuenta, estado |
| `editar` · `campana` | campos cambiados (nunca la frase ni el texto de la landing completos: solo cuáles) |
| `editar_landing` · `campana` | `registro` y cantidad de preguntas |
| `completar_paso` · `campana` | el paso |
| `publicar` / `terminar` · `campana` | estado antes y después |
| `registrar` / `cambiar_estado` · `cuenta_anuncios` | plataforma y estado; nunca `secreto_ref` |
Lo que llega por la landing o Meta deja la auditoría de seguimiento (actor `sistema`); `webhooks_recibidos` es su propio registro.
No se guardan nombres, teléfonos, textos de formularios ni tokens.

## 11. Pruebas (los cinco tipos, `arquitectura.md` §7)
- **Unitarias:** dominio (estado de la campaña y transiciones, orden de los pasos, qué falta para publicar en el orden del
  frontend, código de campaña, preguntas y respuestas válidas, firma bien y mal formada, id determinista del registro) y casos de
  uso con dobles de los puertos (permisos, versión, suspendida, anti-spam, procesador con Meta caído).
- **Integración** (PostgreSQL 18): RLS de cada tabla, rota a propósito; `GRANT` (42501); índices globales con solo
  identificadores; idempotencia de avisos y de registros con pedidos a la vez; orden de los pasos con dos pedidos a la vez;
  transacción única y disparador de prueba que rompe la auditoría; purga.
- **Aceptación:** `// Aceptación: 024-A#` en cada escenario.
- **E2E:** sección «Campañas y leads» de `scripts/e2e.sh` con el servicio real, Keycloak y PostgreSQL reales y la Graph API falsa
  local: crear, completar los seis pasos, publicar, registrarse por la landing, avisos `leadgen` y de WhatsApp **firmados con un
  App Secret de prueba** (incluyendo uno con firma mala), y ver el lead con su campaña en la bandeja.
- **Seguridad** (demostradas fallando: se rompe, se mira que falle y se restaura): firma ausente, ajena y con un byte cambiado;
  verify token malo; 404 uniforme; entradas hostiles; empresa suspendida; ids de otra empresa; datos personales y secretos fuera
  de las trazas; `cargo audit` y `cargo deny` con los crates nuevos.
- `apps/api/tests/sentencias.rs` mide cada ruta nueva; los `GET` no escriben; el `POST` público tiene su tope (con el registro
  completo hecho por seguimiento: ese número se acuerda con la sesión «crm backend»).
