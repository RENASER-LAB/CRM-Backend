# 012 · Tareas

Cada tarea es una pieza completa (código y pruebas) con **un solo responsable**. Hasta 3 implementadores a la vez,
cada uno en su worktree y con su base de prueba; lo pesado pasa por `pesado.sh`. Las migraciones de cada módulo las
escribe una sola tarea. Nada empieza hasta que el dueño apruebe el plan.

| # | Pieza | Responsable | Depende de | Termina cuando |
|---|---|---|---|---|
| T0 | Crates en el workspace: `rig-core` 0.47.2, `rig-agent` 0.47.2, `rig-reqwest` 0.47.2; `platform/src/cliente_http.rs` con reqwest 0.12.28 (tiempo máximo, semáforo, errores tipados) y su fila en AGENTS.md | agente principal | aprobación | `verificar.sh --rapido` en 0 |
| T1 | `empresas`: migración `marcas` y `membresia_marcas` (número siguiente en su carpeta), dominio, repo y lectura en `empresas-api` (CQRS) | implementador A | T0 | pruebas de dominio, caso de uso e integración con RLS |
| T2 | Módulo `archivos` (5 crates): tabla `archivos`, puerto `GuardarArchivo` con adaptador en disco local | implementador B | T0 | guarda, no duplica por huella y aísla por empresa |
| T3 | `publicaciones-domain`: formatos, estados, láminas, hashtags con tope configurable, datos críticos, cita literal y veredicto de QA (portados de n8n) | implementador C | T0 | unitarias, cada regla con su caso que falla |
| T4 | Módulo `ia`: dominio (conexión, ruta, trabajo, topes), migraciones `conexiones_ia`, `ia_rutas`, `ia_trabajos`, `ia_ejecuciones`, `ia_llamadas` y repos SQLx | implementador A | T1 | integración: cola idempotente, un trabajo por conexión, RLS |
| T5 | `ia-outbound`: adaptadores del puente chatgpt (imagen, reqwest 0.12) y de Rig chatgpt (texto y juez), con tiempo máximo, semáforo y errores (429 → sin cupo, 503 → sesión vencida) | implementador B | T0 | servidor falso con Axum: 200, 429, 503 y tiempo vencido |
| T6 | `publicaciones`: migraciones (`publicaciones`, `publicacion_laminas`, `publicacion_hashtags`, `publicacion_revisiones`, `reglas_red`), repos, adaptador de `render` y prompts vigentes con `include_str!` | implementador C | T3 | integración y contrato de `render` con servidor falso |
| T7 | Biblioteca: migraciones `documentos` y `documento_fragmentos` (texto completo), herramienta `investigar_biblioteca` ~~y script de importación desde n8n~~ (quitado por el dueño el 2026-12-16) | implementador B | T5 | devuelve la cita literal y bloquea fuentes ya usadas |
| T8 | El arnés del agente (`publicaciones-application::producir`): `rig-agent` con herramientas, topes, espera de cupo con `EncolarAviso`, registro en `ia_ejecuciones` e `ia_llamadas` | agente principal | T4-T7 | `MockCompletionModel`: cada formato, cada tope y cada camino que falla |
| T9 | `inbound` y composición: rutas `/v1/publicaciones/*` con `Actor`, trabajador supervisado de la cola (patrón de notificaciones), `apps/api`, `architecture-tests` y topes de `sentencias.rs` | implementador A | T8 | pruebas HTTP y de arquitectura con casos negativos |
| T10 | E2E: `scripts/e2e.sh` con puente y `render` falsos; los tres formatos quedan `por_aprobar` | agente principal | T9 | `verificar.sh` en 0 y E2E pasado; cuenta real solo si el dueño la autoriza |

> **T7, la parte del «script de importación desde n8n», se quitó por decisión del dueño del 2026-12-16** («Aclarado» 24
> de la spec): no se importa nada de n8n y la biblioteca empieza vacía. El resto de T7 (migraciones, búsqueda y fuentes
> usadas) sigue. Sin fuentes, el carrusel se redacta con tema y brief y sale con el aviso `sin_fuente_de_biblioteca`
> («Aclarado» 25).

Orden: T0 → (T1, T2, T3) en paralelo → (T4, T5, T6) en paralelo → T7 → T8 → T9 → T10 → revisor → verificador → PR.

Coordinación con la sesión «crm backend» (AGENTS.md, «Varios agentes en paralelo»): antes de tocar un archivo compartido
se le avisa qué y por qué; esta spec es dueña del cliente HTTP de `platform` y de las migraciones de `empresas` hasta
que se fusione.

**Al traer main con el PR #9 (OpenAPI) fusionado:** `apps/api/tests/contrato.rs` falla si una ruta de
`modules/*/inbound` no está en `docs/api/openapi.json`. T9 suma a mano las rutas de marcas y de publicaciones (cuerpos,
respuestas, códigos y el error común) siguiendo el patrón de `feature/openapi-swagger-zap`, y comprueba que el escaneo
de ZAP del E2E no saque ningún 500.

**Antes de cada commit** (agente principal e implementadores): `specs/012-agente-publicaciones/compartido.sh`. Si sale
en 1, el commit toca algo compartido: primero se avisa a la sesión «crm backend» y se espera su respuesta.

**Hallazgos menores de la revisión adelantada, y dónde se resuelven:**
- Flyer = 2 láminas (4:5 y 9:16): lo impone y lo prueba T8 al armar el flyer.
- El puente es una sola cuenta para todas las empresas (`Destino.referencia_secreto` no se usa en la imagen): por ahora
  solo Renaser (aviso abierto de términos de OpenAI). Un puente por conexión, cuando haya otra empresa.
- `archivos` en `MODULOS_CQRS` de `architecture-tests`: T9, que ya toca ese archivo (compartido, se avisa antes).
- `rig-agent` sin uso: el arnés va en application y no puede usar Rig. Se decide con el dueño en T8 si se quita.
- `archivos`: bytes huérfanos si la empresa no existe y tipo declarado sin comparar con los bytes; sin efecto entre
  empresas (publicaciones solo pasa empresas válidas). Queda anotado para una spec de limpieza.
- `marcas_nombre_unico` distingue mayúsculas, igual que `empresas`; se mantiene la convención.

**Commits con varios agentes en este worktree (incidente I-002):** nunca `git commit` a secas. Siempre
`specs/012-agente-publicaciones/commit.sh [--avisado] -m "<mensaje>" -- <rutas>`: usa un índice propio (solo lleva esas
rutas) y corre `compartido.sh`. Las URL de las bases de prueba van en variables de entorno, nunca en un archivo compartido
del scratchpad. El commit 667c1d0 («quién puede pedir publicaciones») también trae, por este incidente, la capa
`ia-application` de T4 (EjecutorIa, ServicioColaIa y sus puertos).

**Revisión final (2026-12-15): menores que quedan para después, con su motivo:**
- `ia_ejecuciones.trabajo_id`, `solicitado_por` y `conexion_id` van vacíos: el consumo no se atribuye a un pedido ni a una
  persona, y el «un en_curso por conexión» lo cuida solo el semáforo del proceso (una instancia). Pide sumar el trabajo y
  quien pidió al contrato de `ServicioIa`; va con la atribución de costos.
- La auditoría del pedido guarda el id del trabajo con entidad 'publicacion' y repetir el pedido duplica su fila.
- Un fallo a medias de la entrega deja un borrador huérfano (visible al listar sin filtro).
- GRANT anticipados (INSERT en `conexiones_ia` e `ia_rutas`, UPDATE de `secreto_ref`, INSERT en
  `publicacion_revisiones`): los usarán la pantalla de conexiones y la aprobación (otras specs).
- Crates vacíos (`ia-inbound`, `archivos-inbound`, `publicaciones-api`) y getters sin comentario, como en empresas.

**Después de este PR (cuando #17 y #21 de la sesión «crm backend» estén en main):** un PR chico que conecte
`AvisarCoordinacion` en `apps/api` con `notificaciones_api::Aviso::IaSinCupo` y
`usuarios_api::ConsultaPersonas::miembros_con_rol(empresa, "Coordinación de marketing")`: un aviso por persona; si algo
falla, solo una traza con ids. Hasta entonces el aviso queda en trazas y en el estado del pedido.
