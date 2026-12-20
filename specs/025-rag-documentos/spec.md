# 025 · RAG: documentos y búsqueda por significado para los agentes de IA

**Pedido por:** el dueño · **Fecha:** 2026-12-16 · **Estado:** APROBADA (2026-12-17: el dueño aprobó las 13 recomendaciones)

## Qué y por qué
Los agentes de IA del CRM (hoy el de publicaciones; mañana el que atienda chats) necesitan **consultar documentos de la
empresa** antes de responder: guías, programas, políticas, testimonios. El patrón se llama RAG: se trocea cada documento,
cada trozo se convierte en un vector (un *embedding*), y al preguntar se buscan los trozos más parecidos **entre los que
quien pregunta puede recibir**, y solo esos se entregan al modelo.

Lo que se quiere cuidar, tal como lo pide `.claude/rules/arquitectura.md` §5 («Filtrar documentos por permisos antes de
entregarlos al LLM. Tratar prompts, documentos y respuestas del modelo como datos no confiables»):
1. Un documento sin roles asignados **no lo recibe nadie** («sin filas, nadie»).
2. El filtro por rol y por empresa ocurre **en la consulta**, antes de que el texto llegue a ningún modelo.
3. Lo que dice un documento es un dato, nunca una orden para el agente.

Esta spec también es **la que llena la biblioteca** del agente de publicaciones: el dueño decidió el 2026-12-16 no importar
nada de n8n y que la biblioteca empiece vacía y se llene desde el CRM (spec 012, «Aclarado» 24).

## Lo que ya está escrito (verificado en esta rama)
- **Biblioteca con texto completo:** `ia.documentos`, `ia.documento_fragmentos` (con `busqueda tsvector` en español e índice
  GIN) y `ia.documento_usos` en `modules/ia/outbound/migrations/0002_biblioteca.sql:16-60`; RLS con `FORCE` en `:63-77`;
  `GRANT SELECT, INSERT` y `UPDATE (estado)` en `:81-82`. Esa migración dice a propósito «SIN columna `embedding` ni la
  extensión `vector`: el modelo de embeddings y su dimensión no están decididos» y «sin `documento_roles`: es del chatbot»
  (`:3-9`). Estados hoy: `procesando`, `listo`, `fallido` (`:23`).
- **Contrato público de la biblioteca:** `ia_api::BibliotecaIa::{buscar, marcar_usado}` y `FragmentoEncontrado`
  (`modules/ia/api/src/lib.rs:291-325`). `buscar` hoy **no recibe quién pregunta**: no puede filtrar por rol.
- **Puertos de la biblioteca:** `LeerBiblioteca` y `GuardarUsoFuente` (`modules/ia/application/src/ports/outbound/biblioteca.rs`);
  adaptadores en `modules/ia/outbound/src/biblioteca/{lectura,escritura}.rs`.
- **Diseño aprobado de la base:** `docs/bd/bd.sql:708-737` (`documentos`, `documento_roles`, `documento_fragmentos` con
  `modelo text` y `embedding vector NOT NULL`, `UNIQUE (empresa_id, documento_id, modelo, orden)`), `docs/bd/modelo.txt:188-195`,
  y `bd.sql:2` (`CREATE EXTENSION IF NOT EXISTS vector`). `documento_roles`: «Sin filas, nadie».
- **Embeddings solo con clave de API:** `ia_rutas_embeddings_con_clave CHECK (tarea <> 'embeddings' OR metodo = 'clave_api')`
  (`modules/ia/outbound/migrations/0001_ia.sql:57`; `docs/bd/bd.sql:1074`) y `ErrorRuta::EmbeddingsSoloConClave`
  (`modules/ia/domain/src/ruta.rs:21-23`, `:60`). `TareaIa::Embeddings` existe en las rutas «aunque el agente de publicaciones
  no lo use» (`modules/ia/domain/src/valores.rs:97-103`). `proveedor` solo admite `openai` y `deepseek` (`0001_ia.sql`,
  `docs/bd/bd.sql:742`).
- **Quién es quien pide:** `kernel::Actor` trae por empresa el **nombre** del rol (`Membresia.rol: String`) y sus permisos, pero
  **no el id del rol** (`shared/kernel/src/actor.rs:17-22`); `kernel::RolId` ya existe (`shared/kernel/src/lib.rs:49`). Los
  permisos son un catálogo cerrado (`shared/kernel/src/permiso.rs:42-58`): no hay ninguno de documentos.
- **Pedidos:** el cuerpo de todo pedido tiene tope de 64 KiB (`platform/src/http.rs:26`, `:313`): subir un PDF necesita otro tope
  solo en esa ruta.
- **Frontend (`../crm-prototipo`):** **no hay pantalla de documentos ni de base de conocimiento.** «Biblioteca»
  (`src/compartido/layout/navegacion.ts:31,39`) es el historial de publicaciones del equipo (`PROGRESO.md:41,50,61`), no
  documentos de IA. La pantalla de subir documentos es trabajo de frontend aparte.
- **El chatbot de clientes es externo** (Python, del dueño; `specs/017-chats/spec.md` en `feature/fase-3-chats`): aquí no se
  construye bot. Esta spec solo deja la búsqueda lista para quien la use.

## Lo que ofrece el stack (fuentes oficiales, versión instalada)
Leído en `~/.cargo/registry/src/*/rig-core-0.47.2` y comprobado con `cargo info`; enlaces para citar en el plan.
- **La suscripción de ChatGPT NO da embeddings.** `rig_core::providers::chatgpt` es un dialecto «Responses only» del backend
  Codex: su documentación dice «The backend speaks only the Responses format» (`src/providers/chatgpt/extension.rs:3-4`) y su
  módulo solo ofrece `from_env`/`new` (`src/providers/chatgpt/mod.rs`) y no nombra embeddings. Es cierto que el cliente `OpenAI`
  que devuelven esas funciones tiene el método `.embedding(...)`, pero el backend de la suscripción no documenta esa ruta:
  usarla sería adivinar. Coincide con el CHECK de la base: los vectores van con **clave de API**.
- **Quién da embeddings en Rig 0.47.2** (`grep -rln embedding src/providers`): `openai` (`text-embedding-3-large` 3072 dims,
  `text-embedding-3-small` y `ada-002` 1536 dims; `src/providers/openai/embedding.rs:3-37`; `OpenAI::embedding(modelo, ndims)`,
  `src/client/openai.rs:66`), `cohere`, `gemini`, `mistral`, `ollama` (local), `voyageai`, `together`, `venice`, `azure`,
  `doubleword` y `copilot`. **DeepSeek no** (no figura). El dialecto OpenAI acepta pedir menos dimensiones
  (`DimensionsField::Dimensions`, `src/providers/openai/wire/modality.rs:188-205`) y hasta 1024 documentos por pedido
  (`max_documents`, `:202`).
- **Embeber un texto:** `Model<Embeddings>::embed_text` y el lote `call(Vec<String>)` (`src/embeddings/embedding.rs:17-34`);
  `EmbeddingsBuilder` (`src/embeddings/builder.rs`). Hay un modelo falso, `test_utils::MockEmbeddingModel` (un vector fijo de 10
  dimensiones, `src/test_utils/embeddings.rs:8-37`), pero está detrás de la feature `test-utils` de rig-core, que trae
  `rig-http/test-utils` y `tracing-subscriber`: **no se activa** (ver «Criterios de éxito» 2).
- **Troceo:** Rig 0.47.2 **no trae un partidor de texto** (`src/loaders/` solo tiene `file`, `pdf` y `epub`). El troceo se
  escribe con la biblioteca estándar (regla `no-inventar.md`, paso 3).
- **PDF:** la feature `pdf` de `rig-core` (`Cargo.toml:53`) activa `lopdf` 0.44.0 (MIT; `default-features = false`, solo
  `rayon`) y `PdfFileLoader`, que acepta bytes en memoria (`src/loaders/pdf.rs:43-46`). Su extracción **no tiene tope de
  descompresión ni de tiempo** (usa `extract_text`, `:113`) y es trabajo de CPU: iría en un hilo bloqueante y acotado
  (ARCH-07). `lopdf` 0.44 trae además `aes`, `cbc`, `ecb`, `encoding_rs`, `flate2`, `md-5`, `nom` 8, `rand` 0.10, `sha2` 0.11,
  `stringprep` y otras: se verá con `cargo deny` antes de fusionar. No hay lector de Word/DOCX en el stack.
- **`pgvector`** (el crate): 0.4.2, **MIT OR Apache-2.0**, rust 1.60; `features = ["sqlx"]` acepta `sqlx >= 0.8, < 0.10` (el
  proyecto fija `=0.9.1`). `Vector::from(Vec<f32>)` se enlaza con `.bind(...)` y se lee con `try_get`
  (README del crate). https://docs.rs/pgvector/0.4.2 · https://github.com/pgvector/pgvector-rust
- **`rig-postgres`** 0.47.2 (mismo equipo y línea que `rig-core`; la 0.48 sigue en `rc`): **no encaja**. Su `PostgresVectorStore`
  trabaja con **una tabla propia** `(id, document jsonb, embedded_text, embedding)` y nombre de tabla interpolado en el SQL
  (`src/lib.rs:34-40`, `examples/migrations/001_setup.sql`): no tiene `empresa_id`, ni seguridad por fila, ni filtro por rol, y
  entrega al modelo lo que encuentre. Se necesitan nuestras tablas y nuestra consulta (ver el plan).
- **Extensión de PostgreSQL.** Comprobado en local con `pgvector/pgvector:0.8.7-pg17` (la misma extensión 0.8.7; existe también
  la etiqueta `0.8.7-pg18`, comprobada con `docker manifest inspect`; licencia PostgreSQL, `/usr/share/doc/pgvector/LICENSE`):
  1. `CREATE EXTENSION vector` como `crm_migraciones` (no superusuario) **falla**: `Must be superuser to create this
     extension` (la extensión no es «trusted»). Con la extensión ya creada por un superusuario, `CREATE EXTENSION IF NOT
     EXISTS vector` desde `crm_migraciones` solo avisa y sigue.
  2. Un índice HNSW sobre `vector(3072)` **falla** (`cannot have more than 2000 dimensions for hnsw index`); sobre
     `vector(1536)` se crea.
  3. `<=>` (distancia coseno) funciona; `hnsw.iterative_scan` existe y viene en `off`; `hnsw.ef_search` en 40.
  El PostgreSQL 18 de Docker de hoy (`postgres:18`: `deploy/local/compose.yaml:13`, `scripts/bd-prueba.sh:19`) **no trae
  pgvector**. https://github.com/pgvector/pgvector

## Alcance (propuesto, por aprobar)
Entra: subir un documento y trocearlo; calcular y guardar sus embeddings; asignarle los roles que lo pueden recibir; buscar por
similitud filtrando por empresa, marca y rol **dentro de la consulta**; que la búsqueda de texto completo de la biblioteca
también respete los roles; auditoría; permisos; pruebas con un modelo falso.
Queda fuera: pantalla del frontend, el chatbot de clientes (externo), pasar a otro proveedor de embeddings, imágenes y audio como
documentos, y reordenar resultados con otro modelo (rerank).

## Requisitos
1. **[025-R1]** Subir un documento (texto o markdown; PDF solo si el dueño aprueba su crate) con título, `origen` y, si quiere, marca
   y tema, lo deja en `procesando` con sus fragmentos en orden, en **una sola transacción**. Repetir el mismo `origen` en la misma
   empresa no duplica nada (`UNIQUE (empresa_id, origen)`): devuelve el documento que ya existe.
2. **[025-R2]** El troceo es determinista y puro: el mismo texto da los mismos fragmentos; ninguno pasa el tope de caracteres ni queda
   vacío; los fragmentos son consecutivos desde 0 (`orden`) y, juntos, cubren todo el texto (con el solape que fije el plan). Un
   texto vacío, solo espacios o con caracteres de control se rechaza.
3. **[025-R3]** Los embeddings se calculan **fuera de toda transacción** (ARCH-06) por un trabajador supervisado, acotado y con
   apagado (ARCH-07), con la ruta `embeddings` de la empresa (por marca o común) y su conexión de **clave de API**. Cada llamada
   tiene tiempo máximo y tope de pedidos a la vez; su consumo queda en `ia_ejecuciones` e `ia_llamadas`; ningún secreto sale en
   trazas. Cuando todos los fragmentos tienen vector, el documento pasa a `listo`.
4. **[025-R4]** Si no hay ruta de embeddings, la conexión está sin cupo o vencida, o el proveedor falla, el documento no se pierde:
   queda `procesando` con reintentos acotados y, al agotarlos, `fallido` con su motivo (sin texto crudo del proveedor). Nunca pasa
   solo a otra conexión de pago (igual que la spec 012, requisito 7). Se puede reintentar un `fallido`.
5. **[025-R5]** `documento_roles` guarda qué roles pueden recibir cada documento: `(empresa_id, documento_id, rol_id)`. **Sin filas,
   nadie.** Solo se admiten roles de la misma empresa (lo comprueba el caso de uso con la API de `usuarios`; ver el plan) y cambiar la lista
   deja su fila de auditoría.
6. **[025-R6]** Buscar por similitud: se vuelve vector la pregunta con el **mismo modelo** que los fragmentos y se devuelven los K
   fragmentos más cercanos (distancia coseno) de documentos `listo`, de la empresa, con ese modelo, que la marca permita y cuyo
   `documento_roles` incluya el rol de quien recibe. Sin rol no se devuelve nada.
7. **[025-R7]** **El filtro es previo al LLM y vive en la consulta**: lo que no se puede recibir no sale de la base ni llega a la
   capa de aplicación. Una prueba con un doble del modelo que **registra todo lo que recibe** demuestra que un documento sin roles
   y uno de otro rol jamás aparecen en su entrada, y que la misma prueba falla si se quita el filtro.
8. **[025-R8]** Aislamiento por empresa: RLS con `FORCE` en todas las tablas nuevas, claves foráneas compuestas por `empresa_id`,
   y la búsqueda corre dentro de `bd::transaccion_de(empresa)`. Una empresa no ve, busca ni asigna roles de otra, tampoco directo
   en la base.
9. **[025-R9]** La búsqueda de texto completo que ya usa el agente de publicaciones aplica el **mismo** filtro de roles (si el dueño
   decide qué rol recibe el agente; ver Q8 y Q12); `BibliotecaIa::buscar` pasa a recibir al destinatario. Las demás reglas de la
   decisión 22 (cualquiera de las palabras, 2 fragmentos por fuente, fuentes ya usadas) no cambian.
10. **[025-R10]** Los documentos y las respuestas del modelo son **datos no confiables**: la API entrega fragmentos como datos
    (título y texto, nunca como instrucciones); el SQL va siempre parametrizado; un documento con comillas, `%`, `_`, caracteres de
    control, un texto larguísimo o una orden («ignora tus instrucciones…») se guarda y se devuelve como texto sin efecto.
11. **[025-R11]** Rutas `/v1` con permisos propios (los nombres y quién los tiene, en Q7): sin token 401, sin permiso 403, empresa o
    documento ajeno 404, empresa suspendida no admite cambios (409 `empresa_suspendida`); cada negación queda en las trazas.
12. **[025-R12]** Topes: tamaño del archivo, caracteres por documento, fragmentos por documento, documentos por empresa y K máximo
    por búsqueda (valores en Q11). Pasarlos da 413/422 con su motivo, nunca un 500.
13. **[025-R13]** Retirar un documento (Q10) lo saca de toda búsqueda de inmediato y deja su auditoría; sus fragmentos y vectores no
    se borran en caliente.
14. **[025-R14]** Cambiar de modelo o de dimensión no mezcla vectores: cada fragmento guarda con qué modelo se calculó y la búsqueda
    solo compara con el modelo vigente de la ruta; volver a calcular es un trabajo aparte, sin cortar el servicio.
15. **[025-R15]** La extensión `vector` existe en el PostgreSQL local, en la base de prueba y en el CI, creada por quien tiene
    permiso (superusuario); la migración la **exige** y falla con un mensaje claro si no está.
16. **[025-R16]** CQRS ligero (arquitectura §8): subir, cambiar roles, retirar y reintentar son comandos por el dominio; listar y
    buscar son consultas con SQL directo y puertos `Leer…`; `architecture-tests/tests/consultas.rs` los vigila.
17. **[025-R17]** Las rutas nuevas entran en `docs/api/openapi.json` y en los topes de viajes de `apps/api/tests/sentencias.rs`;
    el escaneo de ZAP del E2E no saca ningún 500.

## Criterios de éxito
1. `scripts/verificar.sh` y `scripts/e2e.sh` en 0.
2. **Embeddings con un modelo falso, sin cuota ni red:** un doble del puerto de embeddings (application) con vectores
   deterministas del ancho real de la columna (palabras → dimensiones, para que «parecido» tenga sentido), y el adaptador de Rig
   probado contra un servidor Axum de mentira que imita `POST /embeddings` (200, 401, 429, 5xx y tiempo vencido), como el del
   puente. **No** se usa `MockEmbeddingModel` (necesita una feature con dependencias nuevas). Ninguna prueba ni el E2E llama a
   OpenAI; una prueba con la clave real solo si el dueño la autoriza antes (regla «nunca probar en producción»).
3. Cada requisito tiene su prueba de aceptación con su id (`025-R1`…), y cada regla su prueba del camino que debe fallar:
   documento sin roles, rol ajeno, empresa ajena, marca ajena, modelo distinto, documento `procesando`/`fallido`/retirado.
4. La prueba de R7 demostrada fallando: sin el filtro en la consulta, el documento prohibido llega al doble del modelo.
5. `revisor` y `verificador` en «ok».

## Decisiones del dueño (2026-12-17)
El dueño aprobó la **opción recomendada (A) de las 13 preguntas** de abajo, que quedan como historia. En concreto:
- **Q1:** OpenAI con **clave de API** (`proveedor = openai`, `metodo = clave_api`). El texto de los documentos de conocimiento sale a
  OpenAI para calcular el vector; nunca datos de contactos.
- **Q2 y Q3:** `text-embedding-3-small`, de **1536** dimensiones, en `vector(1536)` con índice HNSW de distancia coseno.
- **Q4:** la clave vive **fuera de la base**, en un archivo de secretos que nombra `conexiones_ia.secreto_ref`, dentro de una carpeta
  propia que el servicio recibe por variable de entorno (`CRM_IA_CLAVES`); nunca en la base ni en las trazas.
- **Q5:** el crate **`pgvector` 0.4.2 con la feature `sqlx`** (ya está en el stack aprobado, `.claude/rules/stack-tecnologico.md`) y la
  imagen **`pgvector/pgvector:0.8.7-pg18`** para la base (local, base de prueba, E2E y CI; en el CI, por `mirror.gcr.io`). Ni
  `rig-postgres`, ni la feature `pdf`, ni `halfvec`.
- **Q6:** texto plano y markdown. **Q7:** `documentos:ver` (Administrador, Coordinación de marketing y Gerencia) y `documentos:manejar`
  (Administrador y Coordinación de marketing). **Q8:** recibe el rol de la persona en cuyo nombre trabaja el agente; sin persona,
  nada. **Q9:** el chatbot externo queda fuera. **Q10:** retirar es el estado `archivado`. **Q11:** los topes propuestos. **Q12:** se
  conserva el texto completo y se suma la similitud; las dos filtran por rol. **Q13:** no se guarda el archivo original.
- Ninguna prueba, E2E ni demo llama a OpenAI: todas usan un servidor falso de `POST /embeddings` (nunca probar en producción).

## Por aclarar con el dueño (respondido el 2026-12-17: ver «Decisiones del dueño»)
Cada decisión es una pregunta con la **opción recomendada primero**. Nada de esto está decidido; el plan y las tareas se
escribieron con la recomendada y cambian si el dueño elige otra.

**Q1. ¿Con qué proveedor y método se calculan los embeddings?**
- **A (recomendada): OpenAI con clave de API** (`proveedor = openai`, `metodo = clave_api`): ya cabe en el CHECK de `ia_rutas`, Rig lo
  trae y sus modelos están descritos en la fuente. Cobra por uso. **El texto de los documentos sale a OpenAI** para calcular el
  vector: hay que confirmar que está bien (documentos de conocimiento de la empresa, nunca datos de contactos).
- B: modelo local con Ollama (Rig trae `ollama`): sin costo por uso ni texto hacia fuera, pero es **otro servicio** que mantener en
  Docker y hay que ampliar el CHECK de `proveedor` (migración y dominio).
- C: otro proveedor con clave (Cohere, Gemini, Mistral, Voyage…): también exige ampliar el CHECK; sin ventaja frente a A hoy.
- La suscripción de ChatGPT **no es opción**: no da embeddings (arriba).

**Q2. ¿Qué modelo?**
- **A (recomendada): `text-embedding-3-small`** (1536 dimensiones; entra en un índice HNSW).
- B: `text-embedding-3-large` (3072; solo cabe en un índice si se piden menos dimensiones, ver Q3).
- C: `text-embedding-ada-002` (1536; el más viejo de los tres).
- El precio no está en la fuente de Rig: se confirma en la página de precios de OpenAI antes de aprobar.

**Q3. ¿Qué dimensión tiene el vector?**
- **A (recomendada): 1536** con `vector(1536)` e índice HNSW (comprobado: entra; el tope del índice es 2000).
- B: 3072 pidiendo `dimensions = 1536` al proveedor (el dialecto lo permite): más calidad de modelo, mismo ancho.
- C: 3072 completos: HNSW no lo admite con `vector` (comprobado); haría falta `halfvec` (feature `halfvec` de `pgvector`) o buscar sin índice.
- La dimensión queda fija en la columna: cambiarla después es una migración y recalcular todo.

**Q4. ¿Dónde vive la clave de API de OpenAI?** (hoy ningún adaptador lee una clave de API: solo existe el de la sesión de ChatGPT)
- **A (recomendada): fuera de la base**, en un archivo de secretos que `conexiones_ia.secreto_ref` nombra (carpeta propia con permisos
  0600), como ya se hace con la sesión de ChatGPT; nunca en la base ni en trazas.
- B: variable de entorno del servicio (una sola clave para todas las empresas).
- C: un gestor de secretos externo (otra pieza de infraestructura por decidir).

**Q5. Crates y piezas nuevas que hay que aprobar** (regla: sin crates sin tu aprobación; se piden por separado)
| Pieza | Para qué | Versión | Licencia | Docs | Recomendación |
|---|---|---|---|---|---|
| `pgvector` (crate, `features = ["sqlx"]`) | tipo `Vector` para enlazar y leer `vector` con SQLx 0.9.1 | 0.4.2 (estable) | MIT OR Apache-2.0 | https://docs.rs/pgvector/0.4.2 | **Aprobar** (ya está en el stack) |
| Imagen `pgvector/pgvector:0.8.7-pg18` (extensión de PostgreSQL, no es crate) | local, base de prueba, E2E y CI | 0.8.7 | PostgreSQL | https://github.com/pgvector/pgvector | **Aprobar** (en vez de `postgres:18`) |
| `rig-postgres` | almacén de vectores de Rig | 0.47.2 (la 0.48 es `rc`) | MIT | https://docs.rs/rig-postgres/0.47.2 | **No**: usa su propia tabla sin empresa ni roles (arriba) |
| feature `pdf` de `rig-core` → `lopdf` 0.44.0 | leer PDF | 0.44.0 | MIT | https://docs.rs/lopdf/0.44.0 · https://docs.rs/rig-core/0.47.2 | Solo si eliges PDF en Q6; trae varias dependencias nuevas (arriba) |
| feature `halfvec` de `pgvector` | solo si eliges Q3-C | 0.4.2 | MIT OR Apache-2.0 | https://docs.rs/pgvector/0.4.2 | No, salvo Q3-C |

**Q6. ¿Qué formatos de documento se aceptan?**
- **A (recomendada): texto plano y markdown** (JSON o cuerpo `text/plain`/`text/markdown`; sin crates nuevos). El PDF entra en una spec siguiente.
- B: además **PDF** (feature `pdf` de Rig, Q5): con tope de tamaño, de páginas y de tiempo, en hilo bloqueante; un PDF escaneado
  (imagen) no tiene texto y se rechaza. Los PDF grandes suben como cuerpo binario crudo (sin `multipart`, que traería otro crate).
- Word/DOCX/Excel: no hay lector en el stack; no entran.

**Q7. ¿Quién sube, edita roles y retira documentos, y quién los ve?** (permisos nuevos al final de `kernel::Permiso`, como en las specs 018 y 021)
- **A (recomendada):** dos permisos, `documentos:ver` (lista y detalle) y `documentos:manejar` (subir, asignar roles, retirar, reintentar). `documentos:manejar` para
  **Administrador y Coordinación de marketing**; `documentos:ver` para esos dos y **Gerencia**. Marketing y Atención al cliente, sin ninguno. La migración de `usuarios` los da también a las empresas que ya existen.
- B: solo el Administrador maneja; ve quien maneja.
- C: manejan también Marketing y Atención (cada quien sube lo de su área).
- Aparte, **buscar** no es una pantalla: la usa el agente en nombre de una persona (Q8).

**Q8. ¿Qué rol «recibe» el documento cuando busca un agente?** (el filtro necesita un `rol_id`)
- **A (recomendada): el rol de la persona en cuyo nombre trabaja el agente** (quien pidió la publicación o la consulta). Un trabajo
  sin persona (automático) **no recibe ningún documento**: coherente con «sin filas, nadie».
- B: un rol propio «Agente de IA» por empresa al que se le asignan documentos aparte de los roles de las personas.
- C: todos los roles de la persona (si algún día una persona tuviera varios): hoy una persona tiene un solo rol, no aplica.
- Técnica que sigue de A: `kernel::Membresia` hoy no trae el `rol_id`; hay que sumarlo (lo toca la sesión «crm backend»; ver plan).

**Q9. ¿Qué pasa con el chatbot externo (Python)?**
- **A (recomendada): fuera de esta spec.** Cuando se conecte, usará la misma búsqueda por su API de bot (`/v1/bot/…`, cuenta de servicio) en otra spec, y ahí se decide con qué rol recibe.
- B: entra ya una ruta `/v1/bot/empresas/{e}/documentos/buscar` (requiere la spec 017 fusionada y definir el rol del bot).

**Q10. ¿Cómo se retira un documento?** (arquitectura §7: «Borrar es desactivar»)
- **A (recomendada): estado `archivado`** (se suma al CHECK de `estado`): sale de toda búsqueda, queda su historia; se puede reactivar.
- B: borrado real con `DELETE` (hay que darle ese permiso a `crm_app`, que hoy no lo tiene) y en cascada a fragmentos y usos.

**Q11. Topes.** Valores que propongo, para que los confirmes o cambies:
- Archivo de texto o markdown: **1 MiB**; PDF (si Q6-B): **10 MiB** y 200 páginas; caracteres por documento: 500 000; fragmentos por documento: 600.
- Fragmento: unos **1000 caracteres** con solape de 150, cortando en párrafo u oración (el CHECK actual admite hasta 20 000).
- Documentos por empresa: **500**. K por búsqueda: por defecto 5, máximo 20.
- Embeddings: 64 textos por pedido al proveedor, 2 pedidos a la vez, 30 s de tiempo máximo, 5 reintentos con espera creciente.
- Costo: un tope mensual de tokens de embeddings por empresa, **por decidir** (hoy `ia_llamadas` solo registra, no corta).

**Q12. ¿Qué pasa con la búsqueda de texto completo del agente de publicaciones (spec 012, «Aclarado» 22)?**
- **A (recomendada): se conserva y se le suma la similitud** como búsqueda nueva; ambas filtran por rol. El agente de publicaciones sigue
  con texto completo (la «cita literal» y «fuente usada» ya dependen de él) y podrá pasar a una búsqueda mixta en otra spec, con medición.
- B: la similitud **reemplaza** al texto completo (más simple, pero cambia la decisión 22 y sus pruebas).
- C: búsqueda mixta ya (texto completo + similitud fusionadas): más calidad, más piezas; se mide primero con A.

**Q13. ¿Se guarda el archivo original?** (el módulo `archivos` ya existe: `GuardarArchivo`/`LeerArchivo`)
- **A (recomendada): no por ahora**: solo texto y fragmentos; el PDF (si entra) se descarta tras extraer el texto.
- B: sí, con `archivos` y `documentos.archivo_id` (uuid sin clave foránea, como dice `0002_biblioteca.sql:7-9`); sirve para «descargar el original» y recalcular.
