# 012 · Plan técnico del agente de publicaciones

**Estado:** aprobado por el dueño el 2026-12-15 en el artifact «Plan del agente de publicaciones»
(https://claude.ai/artifact/2WZ7javaDMC3okXDrBpGMC), con la tabla nueva `publicaciones.reglas_red`.
Base: `spec.md` (aclarada) y tres lecturas de la fuente oficial (rig-core 0.47.2 en `~/.cargo/registry`, el código del
backend en esta rama y `~/Documentos/N8NPublicaciones`).

## 1. Hallazgos que cambian el plan
1. **El agente no viene en `rig-core` 0.47.2.** Desde la 0.41, `AgentBuilder`, `ToolSet`, el tope de turnos y la
   salida tipada viven en `rig-agent` (CHANGELOG de rig-core:606; `src/lib.rs:15-16`). https://docs.rs/rig-agent/0.47.2
2. **`from_env()` de los proveedores necesita la feature `reqwest`**, que trae `rig-reqwest` 0.47.2 → **reqwest 0.13**
   (su `Cargo.toml`). El login con Keycloak fijó reqwest **0.12.28** para no duplicar. Sin esa feature se conecta con
   `OpenAIConfig::from_env_with(&DIALECT)?.connect(http)` y un cliente que implemente `HttpClientExt` de `rig-http`.
3. **`schemars` 1** llega siempre con rig-core (lo reexporta como `rig_core::schemars`). Los argumentos de las
   herramientas y las salidas JSON se describen con `JsonSchema` (`src/tool/schema.rs:35`).
4. **Faltan tablas de las que depende:** `marcas`, `archivos`, `documentos` y `documento_fragmentos` todavía no son
   migraciones. `membresias` no tiene `UNIQUE (empresa_id, id)`, que el diseño usa para las FK.
5. **La rama sale de `feature/notificaciones`** (pedido del dueño: traer lo que avanzó la otra sesión para no
   duplicar). Ya trae login, CQRS, `Actor`/`Acceso` y notificaciones. Si el dueño fusiona en otro orden, se rebasa.
6. **Contratos de los servicios que se conservan** (leídos en el código):
   - Puente `chatgpt` (`:8791`): `POST /v1/responses` (texto) y `POST /v1/images/responses` (imagen, `gpt-image-2`,
     PNG en base64, 1088x1360 por defecto). Cabecera `x-renaser-token`. 429 `image_plan_limit` = cupo agotado;
     503 `images_reauthorize` o `chatgpt_login_required` = sesión vencida (pide a una persona). 2 imágenes a la vez,
     cola sin tope, 570 s por llamada.
   - `render` (`:8790`): `POST /render` (plantillas de láminas), `POST /cards` (flyer 4:5 y 9:16), `POST /reel`.
     Devuelve PNG en base64 o MP4 binario, nunca URL. Una tarea a la vez, 503 con 20 en cola. `GET /health`, sin token.

## 2. Decisiones del dueño (2026-12-15)
| # | Qué | Decidido |
|---|---|---|
| P1 | Agente de Rig | `rig-agent` 0.47.2 (MIT). https://docs.rs/rig-agent/0.47.2 |
| P2 | Transporte HTTP de Rig | `rig-reqwest` 0.47.2 con reqwest 0.13, **solo dentro de Rig**. El código del proyecto (identidad y el cliente de `platform`) usa una sola versión, reqwest 0.12.28. `deny.toml` no existe en esta base (llega con el PR #2): la excepción «reqwest 0.12 y 0.13» queda anotada aquí y se escribe en `deny.toml` al rebasar sobre main, junto a ISC y 0BSD |
| P3 | Módulos | Dos: `ia` (conexiones, rutas, trabajos, ejecuciones, llamadas y adaptadores de modelo) y `publicaciones` |
| P4 | `marcas` y `archivos` | `marcas` en el módulo `empresas` (migración nueva); `archivos` en un módulo propio, disco local en desarrollo detrás de un puerto |
| P5 | Biblioteca | Importar la de n8n a `documentos`/`documento_fragmentos` y buscar con texto completo de PostgreSQL |
| P6 | Base de la rama | `feature/notificaciones`, para reutilizar lo hecho |
| P7 | Hashtags | Los decide cada cliente: tope por marca y red, configurable. Para Renaser se siembran los valores que hoy usa n8n |

> **P5, la parte de «importar la de n8n», se quitó por decisión del dueño del 2026-12-16** (spec, «Aclarado» 24): la
> biblioteca empieza vacía y se llena desde el CRM (spec aparte). Se borraron el script `importar-biblioteca.sh` y su
> prueba; la búsqueda con texto completo de PostgreSQL sigue igual. Sin fuentes, el carrusel se redacta con tema y brief
> («Aclarado» 25).

**Pendiente de aprobar en este plan:** P7 necesita guardar el tope por marca y red, y el diseño de `docs/bd/` no tiene
dónde. Se propone una tabla `publicaciones.reglas_red` (`empresa_id`, `marca_id`, `plataforma`, `max_hashtags`,
`max_caracteres`), con RLS como las demás.

## Piezas que ya existen y se reutilizan (no se reescriben)
`bd::conectar/migrar/transaccion_de` y `error_almacen` (`platform/src/bd.rs`); `ErrorHttp`, `JsonValido`, `con_capas` y
`rutas_salud` (`platform/src/http.rs`); `config::Config` (variables nuevas ahí); `kernel::Actor`, `Acceso::registrar`,
`id!`, `Version`, `Limite`, `Pagina`; `identidad_inbound::exigir_sesion` en `/v1`; `empresas_api::ConsultaEmpresas`;
`usuarios_api::ConsultaPersonas`; **`notificaciones_api::EncolarAviso`** para avisar a Coordinación (cupo y sesión
vencida); el **trabajador de `notificaciones-inbound`** y `apps/api/src/roles_base.rs` como patrón de la cola
`ia_trabajos` (`FOR UPDATE SKIP LOCKED` con arriendo, tope por vuelta, apagado con `TOPE_APAGADO`); reqwest 0.12.28 ya
aprobado para el puente y `render`. Si hace falta un cliente HTTP con semáforo común, se acuerda con la otra sesión
para ponerlo en `platform`.

## 3. Diseño
### Módulos y crates (según `arquitectura.md` §2-3)
```text
modules/ia/
  api/          contrato público: Tarea, Consumo y el trait que usa publicaciones para pedir texto o imagen
  domain/       Conexion (metodo siwc|codex|clave_api, estado, cupo_vuelve_en), Ruta, Trabajo (estados en_cola →
                en_curso → espera_cupo | terminado | fallido | cancelado) y Topes (pasos, tiempo, imágenes)
  application/  casos: encolar_trabajo, tomar_siguiente, registrar_ejecucion; puertos GuardarTrabajo,
                LeerTrabajos, ModeloTexto, ModeloImagen, JuezImagen
  inbound/      trabajador Tokio supervisado (ARCH-07): toma un trabajo por conexión, con semáforo y cancelación
  outbound/     SQLx (esquema ia) · Rig chatgpt (texto y juez con visión) · puente chatgpt (imagen, reqwest) ·
                clave de API (Rig openai image_generation, apagada) · migraciones
modules/publicaciones/
  api/          eventos y consulta pública de publicaciones
  domain/       Publicacion (formato carrusel|imagen|flyer, estado), Lamina, Hashtags (normalizar y topes por red),
                DatosCriticos del flyer, CitaLiteral y VeredictoQa (el código manda sobre el modelo)
  application/  casos: pedir_publicacion (idempotente), producir (el arnés del agente) y consultas (CQRS §8)
  inbound/      HTTP bajo /v1 (con sesión): POST /v1/publicaciones/pedidos (202),
                GET /v1/publicaciones/pedidos/{id}, GET /v1/publicaciones?estado=por_aprobar
  outbound/     SQLx (esquema publicaciones) · render (reqwest) · biblioteca (texto completo) · prompts · migraciones
```
`apps/api` conecta los dos módulos y arranca el trabajador. `architecture-tests` suma los crates nuevos y la lista de CQRS;
`apps/api/tests/sentencias.rs`, el tope de viajes de cada ruta nueva.

### El agente: modelo + arnés
- **Modelo:** `rig-agent` sobre `rig_core::providers::chatgpt` (texto con la suscripción) según `ia_rutas`.
- **Herramientas** (`rig_core::tool::Tool`, `src/tool/contextual.rs:32`), cada una con `Args: JsonSchema`:
  `investigar_biblioteca`, `generar_imagen`, `editar_imagen`, `revisar_imagen` (juez con otra ruta) y
  `analizar_referencia`. Redactar es la salida JSON del agente, validada contra el schema vigente.
- **Código determinista** (no son herramientas): caption, hashtags (`fixTags`, con el tope de `reglas_red`), datos críticos que pone el sistema,
  comprobar la cita literal, plantillas en `render`, guardar láminas y dejar `por_aprobar`.
- **Topes por trabajo:** pasos (turnos de `rig-agent`), tiempo total, imágenes y un reintento de QA por lámina (como
  hoy). Al pasarlos, `fallido` con motivo.
- **Cupo:** 429 `image_plan_limit` o `insufficient_quota` (no reintentable en `src/provider_response.rs:287`) →
  `espera_cupo` con `siguiente_intento_en`, y aviso a Coordinación con `EncolarAviso`. Nunca pasa sola a la clave.
- **Sesión vencida** (503 del puente o `AuthError`) → `fallido` con `sesion_vencida` y aviso: la reconecta una persona.
- **Registro:** cada paso en `ia_ejecuciones` y cada herramienta en `ia_llamadas`, con `Usage` de Rig
  (`src/completion/request.rs:687`); con la suscripción, `costo_usd` vacío (el diseño lo pide así).

### Formatos (lo que hoy hace n8n, sin los 6 caminos repetidos)
| Formato | Pasos |
|---|---|
| Carrusel | investigar → redactar (`carousel_editorial` 1.6.0) → por lámina: imagen (o plantilla en `render`) → juez (`slide_qa` 1.3) → 1 reintento → `por_aprobar` |
| Post | redactar (`creative_post` 1.4.0, con visión si hay fotos) → imagen (`image_visual`) → juez → `por_aprobar` |
| Flyer | referencia opcional → redactar (`flyer_editorial` 1.1) → datos críticos del sistema → 4:5 y 9:16 → juez (`flyer_qa` 1.1) comparando dato por dato → `por_aprobar` |
Los prompts y schemas vigentes de `registry.json` se copian a `modules/publicaciones/outbound/prompts/` y se cargan con
`include_str!`. Las versiones viejas que no figuran en `registry.json` no se copian.

### Seguridad
RLS `por_empresa` en todas las tablas nuevas (patrón de `0001_usuarios.sql:45-55`), `crm_app` sin DELETE. El token del
puente y las sesiones nunca van en la base: `conexiones_ia.secreto_ref` apunta al secreto. Nada de secretos en trazas.

## 4. Requisito → dónde se implementa → cómo se prueba
| Req. | Dónde | Prueba |
|---|---|---|
| 1 pedido idempotente | `publicaciones-application::pedir_publicacion`, índice único | caso de uso con doble + integración (repetir el pedido) |
| 2 ejecución con ruta y registro | `ia-application`, `ia-outbound` SQLx | `MockCompletionModel` (feature `test-utils`) + integración |
| 3 herramientas con contrato | `ia-outbound` / `publicaciones-outbound` | unitarias por herramienta, JSON inválido debe fallar |
| 4 pasos deterministas | `publicaciones-domain` | unitarias portadas de n8n (hashtags, datos críticos, cita, veredicto) |
| 5 puerto de imagen | `ModeloImagen` + adaptador del puente | servidor falso con Axum: 200, 429, 503, tiempo vencido |
| 6 topes | `ia-domain::Topes`, arnés | modelo doble que nunca termina → `fallido` |
| 7 cupo: esperar y avisar | `ia-application` | 429 falso → `espera_cupo`, sin llamadas extra |
| 8 `por_aprobar`, no publica | `publicaciones-domain` | no existe transición del agente a `aprobada` |
| 9 aislamiento por empresa | RLS | integración con dos empresas |
| 10 sin secretos | adaptadores, trazas | prueba que busca el token en registros y base |
E2E (`scripts/e2e.sh`): pedido real a la API con puente y `render` falsos; luego, solo si el dueño lo autoriza, un
carrusel con una cuenta de prueba.

## 5. Ajustes al empezar (2026-12-15, agente principal)
- **Dónde va Rig:** ARCH-01 prohíbe Rig en `application` (`architecture-tests` ya lo rechaza: `rig-core`, `rig-agent`,
  `reqwest` y `oauth2` están en la lista de infraestructura). Por eso `rig-agent` vive en `ia-outbound` como adaptador,
  y **el arnés** (pasos por formato, topes, reintento de QA, cupo) vive en `publicaciones-application::producir`, que
  solo conoce puertos. Modelo + arnés, con la frontera que pide la arquitectura.
- **Investigar no es una herramienta con vuelta al modelo entre módulos:** como en n8n (WF-05), la búsqueda por texto es
  determinista, el modelo elige el fragmento y el código comprueba la cita literal.
- **`membresia_marcas` queda fuera de T1:** referencia `usuarios.membresias`, que migra después de `empresas`. Va en una
  spec siguiente (ABAC por marca), coordinada con la sesión «crm backend».
- **Huella de `archivos`:** SHA-256 con la función `sha256(bytea)` de PostgreSQL, sin crate nuevo.

## 6. Contrato entre `ia` y `publicaciones` (lo usan T4, T5, T6 y T8)
`ia-api` (solo tipos simples; sin tokio, sqlx, axum ni Rig):
- `Tarea`: `Texto | Imagen | Analisis` (los valores de `ia_rutas.tarea` que usa el agente).
- `ServicioIa` (trait, `async fn` con `+ Send` como los puertos existentes):
  - `texto(empresa, PedidoTexto { marca, tarea, instrucciones, entrada, esquema_json: Option<String>, imagenes: Vec<ImagenEntrada> }) -> Result<RespuestaTexto { texto, consumo }, ErrorIa>`.
    `tarea = Analisis` es el juez con visión (otra ruta que la de redactar).
  - `imagen(empresa, PedidoImagen { marca, prompt, referencias: Vec<ImagenEntrada>, ancho, alto }) -> Result<ImagenGenerada { png: Vec<u8>, consumo }, ErrorIa>`.
- `ColaIa` (trait) sobre `ia_trabajos`, que es el registro del pedido de publicación (tiene `publicacion_id`, vacío al encolar y conectado con `VincularPublicacion` cuando la entrega crea la publicación —issue #54, ia 0009—; `entrada`,
  `estado`, `intentos` y `siguiente_intento_en`): `encolar` idempotente, `tomar_siguiente` (con arriendo, patrón del
  trabajador de notificaciones), `terminar`, `fallar(motivo)` y `esperar_cupo(hasta)`.
- `ErrorIa`: `SinCupo { vuelve_en }`, `SesionVencida`, `SinRuta`, `Tiempo`, `Proveedor`, `SalidaInvalida`, `NoDisponible`.
- `Consumo`: tokens de entrada y salida y `costo_usd: Option` (vacío con la suscripción).
- `ia-application` implementa los dos traits: elige la ruta (`ia_rutas`, marca primero y luego empresa; orden 1 y luego
  el respaldo **solo si está activo**), toma el turno de la conexión (un `en_curso` por conexión) y registra
  `ia_ejecuciones` e `ia_llamadas`. Sus puertos de salida (`ProveedorTexto`, `ProveedorImagen`) los implementa
  `ia-outbound`: Rig `providers::chatgpt` con `rig-agent` para texto y visión, y el puente `chatgpt` con
  `plataforma::cliente_http` para imagen.
- `publicaciones-application` define sus propios puertos (`Redactor`, `Pintor`, `Juez`, `Cola`, `Biblioteca`,
  `Render`, `Archivos`) y `publicaciones-outbound` los implementa llamando a `ia-api`, `archivos-api`, `empresas-api` y
  a `render`. El trabajador vive en `publicaciones-inbound` y llama al caso `procesar_siguiente`.

## 7. Principio de la IA (dueño, 2026-12-15, vía la sesión «crm backend»)
«La IA no hace, el sistema ejecuta»: el modelo solo devuelve texto o JSON. Nunca escribe en la base ni llama a un
repositorio. El arnés guarda por los casos de uso de publicaciones, en nombre de quien hizo el pedido: el pedido guarda
`solicitado_por`, y el trabajador vuelve a comprobar con `Actor` y `Acceso::registrar` que esa persona todavía puede
antes de escribir (si no, el trabajo falla con la negación registrada). El resultado queda `por_aprobar`. La auditoría
(un registro por módulo con `actor_tipo = ia`) usa la forma común que define la sesión «crm backend»: no se crea otra.

## 8. Auditoría común (pieza C de la sesión «crm backend», todavía no en main)
`shared/kernel/src/auditoria.rs`: `Autor::equipo(&Actor) | ia(UsuarioId, herramienta) | sistema()`,
`Cambios::nuevo(antes, despues)` (rechaza claves con token, secret, password, contraseña o api_key),
`EventoAuditoria::nuevo(empresa, autor, accion, entidad).sobre(id).con_cambios(c).negado().en_pedido(id)`, y los puertos
`RegistrarAuditoria` y `ConsultaAuditoria` que cada módulo implementa sobre su tabla. El adaptador inserta con
`plataforma::auditoria::insertar(&mut *tx, sql_insertar_auditoria!("<esquema>"), &evento)` en la misma transacción.
Mientras no esté en main, `ia` y `publicaciones` usan un struct interno mínimo (`DatosAuditoria`) con la misma forma, y
sus tablas ya tienen los mismos CHECK. Cuando llegue, se reemplaza el struct y se suma `ConsultaAuditoria`.
