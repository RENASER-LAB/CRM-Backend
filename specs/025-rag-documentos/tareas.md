# 025 · Tareas

**Aprobada el 2026-12-17.** El dueño eligió las 13 recomendaciones de `spec.md`. El 2026-12-18 el agente de documentos
retomó T2 y T4 a T10 en `feature/spec-025`. El plan recoge los ajustes de la implementación. Cada tarea es una pieza
completa (código y pruebas) con **un solo responsable**. Hasta 3 implementadores a la vez, cada uno en su worktree y con su base de
prueba; lo pesado pasa por `pesado.sh`. Las migraciones de cada módulo las escribe una sola tarea (aquí T2 para `ia` y T1 para la de
`usuarios`). Un commit por cada función terminada, a nombre del dueño. Con lo compartido: primero se avisa a la sesión «crm backend»
(`ListAgents`, `SendMessage`) y se espera su respuesta.

| # | Pieza | Responsable | Depende de | Termina cuando |
|---|---|---|---|---|
| T0 | Aprobaciones y crates: `pgvector` 0.4.2 (`features = ["sqlx"]`) en el workspace y su fila en `deny.toml` si hace falta; imagen `pgvector/pgvector:0.8.7-pg18` en `deploy/local/compose.yaml`, `bd-inicio.sql` y `scripts/bd-prueba.sh` (extensión en `crm` y en `template1`); tope de cuerpo por ruta en `platform/src/http.rs`; fila nueva en `AGENTS.md` | agente principal | aprobación del dueño (Q1-Q5) | `verificar.sh --rapido` en 0 y una base de prueba con `vector` instalado por superusuario |
| T1 | `kernel` y `usuarios`: `Membresia.rol_id`, permisos `documentos:ver` y `documentos:manejar` al final del catálogo, migración de `usuarios` (permisos de los roles base y del Administrador de las empresas que ya existen), `membresias_de` con `rol_id` y consulta de roles de una empresa en `usuarios-api` | implementador A | T0, aviso a «crm backend» | pruebas de catálogo (una compara `kernel::Permiso` con `usuarios.permisos`), de rol y de integración con RLS |
| T2 | `ia-outbound`: migración `0003_rag.sql` (estado `archivado`, columnas de reintento, `modelo` y `embedding vector(1536)`, índice HNSW, `documento_roles`, RLS, políticas del trabajador y `GRANT` mínimos) | implementador B | T0 | integración: falla con mensaje claro sin la extensión; RLS y `GRANT` (no se borra, solo se cambia lo permitido); `0002` intacta |
| T3 | `ia-domain`: `documentos.rs` (estados, `Destinatario`, `Embedding` con dimensión y sin `NaN`, `como_fuente`) y `troceo.rs` (puro) | implementador C | T0 | unitarias: cada garantía del troceo (determinista, sin vacíos, tope, orden, cobertura, UTF-8) y cada regla con su caso que falla |
| T4 | `ia-application`: puertos (`GuardarDocumento`, `GuardarRolesDocumento`, `CambiarEstadoDocumento`, `TomarPendientes`, `GuardarVectores`, `LeerDocumentos`, `BuscarSimilares`, `GenerarEmbeddings`), `ServicioDocumentos`, `buscar_similares` y `EmbeberPendientes`, con dobles en memoria; contrato nuevo en `ia-api` (`RecuperacionIa`, `destinatario` en `BibliotecaIa::buscar`, avisado a quien lleva `publicaciones`) | implementador C | T1, T3 | casos de uso con dobles: idempotencia por `origen`, permisos, sin ruta, sin cupo, reintentos, y el doble del LLM que **registra lo que recibe** (R7, demostrado fallando sin el filtro) |
| T5 | `ia-outbound`: adaptadores SQLx + `pgvector` (escritura, lectura, similitud con filtro de rol/marca/modelo/estado e `iterative_scan`) y el mismo filtro en la búsqueda de texto completo | implementador B | T2, T4 | integración con PostgreSQL con pgvector: aislamiento por empresa, rol ajeno, sin roles, marca, modelo distinto, estados y K resultados con muchos filtrados |
| T6 | `ia-outbound::rig_embeddings`: adaptador de Rig (OpenAI, clave de API, 1536, lotes, tiempo máximo, semáforo, errores 429/401/5xx/tiempo) y lectura de la clave desde `secreto_ref` | implementador A | T4 | servidor Axum falso de `POST /embeddings`: 200, 401, 429, 500, demora; dimensión mal → error; la clave no sale en trazas ni en errores |
| T7 | `ia-inbound`: trabajador de embeddings supervisado (arriendo, tope por vuelta, `Semaphore`, apagado) y rutas `/v1/empresas/{e}/documentos` con `Actor`, topes de tamaño y auditoría | implementador C | T5, T6 | pruebas HTTP (401, 403, 404, 409, 413, 422) y del trabajador (reinicio a medias, reintentos, `fallido`, sin cupo no cambia de conexión) |
| T8 | Composición en `apps/api` (variables nuevas en `Config`, trabajador encendido/apagado), `architecture-tests` (archivos de consultas nuevos y `MODULOS_CQRS`), `docs/api/openapi.json` y topes de viajes en `apps/api/tests/sentencias.rs` | agente principal | T7 | `contrato.rs`, `sentencias.rs` y pruebas de arquitectura con casos negativos en verde |
| T9 | Pruebas de aceptación `025-R1…R17` (id en el nombre) y de seguridad demostradas fallando (empresa, rol, marca, sin roles, entradas hostiles, tope, clave en trazas) | implementador A | T8 | `scripts/aceptacion.sh` y su modo `--seguridad` en 0 |
| T10 | E2E: sección «Documentos» de `scripts/e2e.sh` con servidor falso de embeddings; sube, espera `listo`, el agente lo encuentra con su rol y no con otro; `PROGRESO.md` y `funcionalidades.json` | agente principal | T9 | `verificar.sh` en 0 y `e2e.sh` en 0; prueba con la clave real de OpenAI **solo** si el dueño la autoriza antes |

Orden: T0 → (T1, T2, T3) en paralelo → T4 → (T5, T6) en paralelo → T7 → T8 → T9 → T10 → revisor → verificador → PR.

**Una sola función por commit** y **un PR por feature** (`feature/025-rag-documentos`, sobre `main`). Antes de pasar a T5 y T7 se avisa
a la sesión «crm backend» y a quien lleva `publicaciones`, porque cambian API públicas (`ia-api`) y `kernel`.

**Dos cosas que no se hacen en esta spec** (para que nadie las mezcle): la pantalla de documentos del frontend y el chatbot externo
de clientes; cada una tendrá su spec.

**Si el dueño elige otra opción** en `spec.md`, esta tabla cambia así: Q1-B/C suma una pieza «proveedor local o de otro proveedor» a
T6 y amplía el CHECK de `proveedor` en T2; Q3-B/C cambia la dimensión de T2 y de `DIMENSION_EMBEDDING`; Q6-B suma una tarea de PDF
(extracción en hilo bloqueante con tope, T3/T7) y los crates de `lopdf`; Q8-B suma un rol «Agente de IA» a T1; Q9-B suma una ruta de
bot a T7; Q10-B cambia el estado `archivado` por `DELETE` y su `GRANT` en T2; Q12-B/C reescribe T5 (la búsqueda de publicaciones).
