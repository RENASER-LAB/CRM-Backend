# 025 · Plan técnico del RAG de documentos

**Estado:** APROBADO (2026-12-17). Está escrito con la **opción recomendada** de cada pregunta de `spec.md`, que el dueño aprobó
(ver «Decisiones del dueño» en la spec).
Base: lectura de la fuente instalada (rig-core 0.47.2, pgvector 0.4.2, rig-postgres 0.47.2, lopdf 0.44.0 en
`~/.cargo/registry/src/`), una prueba local con `pgvector/pgvector:0.8.7-pg17`, y el código de `modules/ia` en esta rama.

## 0. Cambios al implementar (2026-12-17, implementador)
Lo que se hizo distinto de lo escrito abajo, y por qué:
- **Migraciones:** la de `ia` es la **0006_rag.sql** (no 0003: las 0003 a 0005 son de otras piezas) y la de `usuarios` es la
  **0019_permisos_de_documentos.sql** (la 0017 es de la fase 5 y la 0018 de la spec 023).
- **El rol de quien recibe** no se suma a `kernel::Membresia` (cambiarla rompía 29 construcciones en otros módulos): `usuarios-api`
  gana un contrato aparte, `RolesDeEmpresa` (`ids_de_roles` y `rol_activo`), que implementa el servicio de consultas de usuarios
  con los puertos que ya tenía. `ia` lo usa por su adaptador `RolesPorApi`.
- **El tope de cuerpo de 2 MiB** de `POST …/documentos` se pone en la misma ruta (`DefaultBodyLimit` de Axum por ruta, en
  `ia-inbound`): `platform/src/http.rs` no cambia.
- **Los vectores pasan por el ejecutor de IA** (`EjecutorIa::embeber`): la misma elección de ruta (marca o común), turno, respaldo
  solo si está activo, `ia_ejecuciones` e `ia_llamadas` que el texto y la imagen. El proveedor se pasa en cada llamada, así el
  ejecutor no cambia de forma.
- **La clave de API** se lee del archivo que nombra `conexiones_ia.secreto_ref` dentro de la carpeta `CRM_IA_CLAVES` (Q4-A); la
  dirección de prueba de los embeddings es `CRM_EMBEDDINGS_URL` (solo `http` en esta máquina), como `CRM_TEXTO_CHATGPT_URL`.
  Se exige un archivo regular privado, sin enlaces simbólicos, y solo se usan rutas de OpenAI. Se revisaron
  [symlink_metadata de Tokio](https://docs.rs/tokio/1.54.2/tokio/fs/fn.symlink_metadata.html) y
  [PermissionsExt de Rust](https://doc.rust-lang.org/std/os/unix/fs/trait.PermissionsExt.html).
- **Claves foráneas.** `documento_roles (empresa_id, rol_id)` apunta al rol de la misma empresa. `documentos.creado_por`
  apunta al usuario si lo hay, como las referencias de la migración 0003.
- **Búsqueda.** Antes de consultar los fragmentos se comprueba que la persona conserve el rol que tenía al pedir el
  vector de su pregunta. Pedir cero resultados indica que se use el valor por defecto de Q11 (5).
- **Origen repetido (025-R1).** Se aplica lo que dicen el requisito y la tabla de rutas. Una subida válida para un
  origen existente devuelve 200 con el documento guardado y conserva tanto el texto como los roles originales, aunque
  el pedido traiga otros. La mención de 409 para este caso contradecía R1.
- **Arriendo de vectores ([#74](https://github.com/RENASER-LAB/CRM-Backend/issues/74)).** El trabajador devuelve la
  [versión de la fila de PostgreSQL](https://www.postgresql.org/docs/18/ddl-system-columns.html) y el vencimiento que
  recibió al tomar el lote. La transacción comprueba ambos antes de aplicar el resultado. Dos tomas, incluso con
  el mismo vencimiento tras reactivar, no se confunden. Se mantienen el esquema y los permisos de la 0006.
- **`hnsw.iterative_scan = strict_order`** (pgvector 0.8, «Iterative Index Scans»: sigue recorriendo el índice hasta juntar `k`
  en orden exacto), fijado con `set_config(…, true)` solo en la transacción de la búsqueda.

## 1. Hallazgos que cambian el plan
1. **La extensión `vector` no la puede crear `crm_migraciones`**: no es superusuario y la extensión no es «trusted» (comprobado:
   `Must be superuser to create this extension`). La crea quien tiene permiso al preparar la base; la migración solo la **exige**.
2. **`postgres:18` no trae pgvector.** Hay que cambiar la imagen de `deploy/local/compose.yaml:13` y de `scripts/bd-prueba.sh:19`
   a `pgvector/pgvector:0.8.7-pg18` (la etiqueta existe; la 0.8.7-pg17 ya está en esta máquina). El CI corre `verificar.sh`, que
   usa `bd-prueba.sh`: se arregla en el mismo cambio.
3. **HNSW no admite más de 2000 dimensiones** con `vector` (comprobado). Con `text-embedding-3-small` (1536) cabe; con 3072 no.
4. **Con índice aproximado y filtros, la búsqueda puede devolver menos de K**: HNSW toma sus candidatos y *después* se aplican la
   empresa, la marca y el rol. pgvector 0.8 trae `hnsw.iterative_scan` (existe, en `off` por defecto; comprobado) para seguir
   explorando hasta juntar K. Se debe **leer su documentación antes de usarlo** (https://github.com/pgvector/pgvector, sección de
   índices iterativos) y medirlo con una prueba (T4): K resultados aunque el filtro deje pocos.
5. **`kernel::Actor` no trae el `rol_id`** (solo el nombre del rol, `shared/kernel/src/actor.rs:17-22`), y el filtro de
   `documento_roles` necesita un id. Hay que sumar `rol_id: RolId` a `kernel::Membresia` y a la función `usuarios.membresias_de`
   (migración nueva de `usuarios`). Es **compartido** (kernel y `usuarios`): se avisa a la sesión «crm backend» (T0).
6. **`BibliotecaIa::buscar` no sabe quién pregunta** (`modules/ia/api/src/lib.rs:303-317`): para que la búsqueda de texto
   completo también filtre por rol (R9) cambia su firma (API pública de `ia-api`, que usa `publicaciones`): se avisa a la sesión
   dueña de `ia` y de `publicaciones` (el agente principal).
7. **El tope de cuerpo es 64 KiB** (`platform/src/http.rs:26,313`). Subir un archivo grande necesita un tope mayor **solo en esa
   ruta** (`DefaultBodyLimit` de Axum por ruta): cambio chico en `platform` (compartido).
8. **Rig no trae partidor de texto** y la suscripción de ChatGPT **no da embeddings** (spec, «Lo que ofrece el stack»). El troceo es
   código propio mínimo con la biblioteca estándar; los vectores van con clave de API.
9. **`rig-postgres` no sirve** (tabla propia sin empresa ni roles): la persistencia y la consulta son SQLx + `pgvector`.
10. **`ia_ejecuciones.conexion_id` es `NOT NULL`**: el cálculo de embeddings sin conexión (sin ruta) no puede registrarse ahí; ese
    caso queda en el estado del documento (`motivo_fallo`) y en trazas.

## 2. Decisiones asumidas (todas por aprobar, ver `spec.md`)
| # | Decisión asumida | Pregunta |
|---|---|---|
| D1 | OpenAI, método `clave_api`, ruta `tarea = embeddings` en `ia_rutas` | Q1 |
| D2 | Modelo `text-embedding-3-small`, **1536** dimensiones, `vector(1536)` e índice HNSW coseno | Q2, Q3 |
| D3 | La clave vive en un archivo de secretos nombrado por `conexiones_ia.secreto_ref`, nunca en la base | Q4 |
| D4 | Crate nuevo: solo `pgvector` 0.4.2 (`features = ["sqlx"]`); imagen `pgvector/pgvector:0.8.7-pg18` | Q5 |
| D5 | Formatos: texto plano y markdown. PDF queda para otra spec | Q6 |
| D6 | Permisos nuevos `documentos:ver` y `documentos:manejar` | Q7 |
| D7 | Recibe el rol de la persona en cuyo nombre trabaja el agente; sin persona, nada | Q8 |
| D8 | El chatbot externo queda fuera | Q9 |
| D9 | Retirar = estado `archivado` | Q10 |
| D10 | Topes de la spec (Q11), todos en constantes con nombre y en `Config` donde cambian por entorno | Q11 |
| D11 | Se conserva el texto completo y se suma la similitud; las dos filtran por rol | Q12 |
| D12 | No se guarda el archivo original | Q13 |

## 3. Diseño
### Dónde vive
Todo en el módulo `ia` (sus cinco crates actuales; **no se crea ningún crate ni módulo**, `arquitectura.md` §2). Archivos nuevos
(nombres por intención de negocio, ARCH-08):
```text
modules/ia/domain/src/documentos.rs        # Documento, EstadoDocumento, Destinatario, Embedding, DIMENSION_EMBEDDING
modules/ia/domain/src/troceo.rs            # trocear(texto, ConfigTroceo) -> Vec<TextoFragmento>   (puro, sin E/S)
modules/ia/application/src/ports/outbound/documentos.rs   # GuardarDocumento, GuardarVectores, TomarPendientes, LeerDocumentos,
                                                          # BuscarSimilares, GenerarEmbeddings (puerto de salida de IA)
modules/ia/application/src/use_cases/documentos.rs        # ServicioDocumentos (comandos y consultas)
modules/ia/application/src/use_cases/embeber.rs           # EmbeberPendientes (un paso del trabajador) y buscar_similares
modules/ia/outbound/migrations/0003_rag.sql
modules/ia/outbound/src/documentos/{escritura,lectura,similitud}.rs   # SQLx + pgvector
modules/ia/outbound/src/rig_embeddings.rs                 # adaptador de Rig (GenerarEmbeddings)
modules/ia/inbound/src/{documentos.rs,trabajador_embeddings.rs}       # rutas /v1 y trabajador supervisado
```
`ia-api` suma (contrato público): `RecuperacionIa::buscar_similares(...)` y el parámetro `destinatario` de `BibliotecaIa::buscar`.

### Entorno y extensión (R15)
- `deploy/local/compose.yaml`: imagen `pgvector/pgvector:0.8.7-pg18`. `deploy/local/bd-inicio.sql` (lo corre `postgres`, superusuario,
  solo en un volumen vacío) suma, después de `CREATE DATABASE crm`, `\connect crm` y `CREATE EXTENSION vector`. En un volumen que ya
  existe no se vuelve a correr: una línea documentada, `docker compose exec bd psql -U postgres -d crm -c 'CREATE EXTENSION IF NOT EXISTS vector'`.
- `scripts/bd-prueba.sh`: misma imagen y, tras crear los roles, `CREATE EXTENSION vector` **en `template1`** (así toda base que cree
  una prueba la hereda; hay pruebas que crean bases aparte) y en `crm`.
- `0003_rag.sql` empieza con un bloque `DO $$ … IF NOT EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'vector') THEN RAISE
  EXCEPTION 'falta la extensión vector: créala como superusuario (deploy/local/bd-inicio.sql)'`. No intenta crearla.

### Tablas (`0003_rag.sql`; la 0002 no se edita)
Diferencias con `docs/bd/bd.sql:708-737`, explicadas (el diseño aprobado se mantiene en su idea):
```sql
-- documentos: sumar estado 'archivado', quién lo subió, y los datos del reintento de embeddings
ALTER TABLE ia.documentos DROP CONSTRAINT documentos_estado_check;   -- nombre automático: confirmar con \d antes
ALTER TABLE ia.documentos ADD CONSTRAINT documentos_estado_valido
  CHECK (estado IN ('procesando', 'listo', 'fallido', 'archivado')),
  ADD COLUMN creado_por uuid,                          -- membresía; uuid sin FK (ARCH-04, como dice 0002:7-9)
  ADD COLUMN intentos smallint NOT NULL DEFAULT 0 CHECK (intentos >= 0),
  ADD COLUMN siguiente_intento_en timestamptz,
  ADD COLUMN motivo_fallo text CHECK (motivo_fallo IN ('sin_ruta','sin_cupo','sesion_vencida','tiempo','proveedor','otro'));

-- fragmentos: el vector y con qué modelo se calculó (vacíos hasta que el trabajador los calcula)
ALTER TABLE ia.documento_fragmentos
  ADD COLUMN modelo text CHECK (char_length(modelo) BETWEEN 1 AND 100),
  ADD COLUMN embedding vector(1536),
  ADD CONSTRAINT fragmento_vector_con_modelo CHECK ((modelo IS NULL) = (embedding IS NULL));
CREATE INDEX documento_fragmentos_vector ON ia.documento_fragmentos
  USING hnsw (embedding vector_cosine_ops) WHERE embedding IS NOT NULL;
CREATE INDEX documento_fragmentos_pendientes ON ia.documento_fragmentos (empresa_id, documento_id) WHERE embedding IS NULL;

-- a quién se le puede entregar cada documento: sin filas, nadie
CREATE TABLE ia.documento_roles (
  empresa_id uuid NOT NULL CONSTRAINT documento_roles_empresa REFERENCES empresas.empresas (id),
  documento_id uuid NOT NULL,
  rol_id uuid NOT NULL,                                -- rol de `usuarios`: uuid sin FK; lo valida el caso de uso
  PRIMARY KEY (empresa_id, documento_id, rol_id),
  CONSTRAINT documento_roles_documento FOREIGN KEY (empresa_id, documento_id) REFERENCES ia.documentos (empresa_id, id)
);
CREATE INDEX documento_roles_por_rol ON ia.documento_roles (empresa_id, rol_id);
```
- **Una fila de vector por fragmento** (no la `UNIQUE (…, modelo, orden)` del diseño): la `UNIQUE (empresa_id, documento_id, orden)`
  de la 0002 se queda, y cambiar de modelo es **recalcular** el fragmento (R14). La búsqueda compara solo `modelo = <vigente>`.
  Si el dueño quisiera dos modelos a la vez, sería otra tabla de vectores: no se hace por ahora.
- **`rol_id` sin clave foránea** a `usuarios.roles` (ARCH-04: no se amarran esquemas de otro módulo; la 0002 ya hace lo mismo con
  `creado_por` y `archivo_id`). El caso de uso valida con `usuarios-api` (consulta nueva `ConsultaPersonas::roles_de_empresa` o
  equivalente, **API pública: se avisa**) que cada rol es de esa empresa. Un rol que desaparece solo deja una fila inofensiva.
- RLS con `FORCE` y la política `por_empresa` en `documento_roles` (copiada de la 0002). Para el trabajador: las políticas
  `del_trabajador_ver` y `del_trabajador_actualizar` sobre `ia.documentos` y `ia.documento_fragmentos` con `app.trabajador = 'ia'`,
  el mismo mecanismo de `ia.ia_trabajos` (`0001_ia.sql:176-184`).
- `GRANT` mínimos: `SELECT, INSERT, DELETE` en `documento_roles` (cambiar la lista = reemplazar el conjunto, con su auditoría; es
  una tabla de pertenencia, no de historia); `UPDATE (estado, intentos, siguiente_intento_en, motivo_fallo)` en `documentos`;
  `UPDATE (modelo, embedding)` en `documento_fragmentos`. Nada de `DELETE` en documentos ni fragmentos.

### Troceo (`ia-domain::troceo`, puro y probable sin base ni red)
`trocear(texto: &str, config: ConfigTroceo) -> Vec<String>` con la biblioteca estándar:
1. Normaliza saltos de línea y rechaza caracteres de control (menos `\n` y `\t`) y texto vacío (R2).
2. Parte por párrafos (línea en blanco) y junta párrafos hasta ~`objetivo` caracteres (1000); un párrafo más largo se parte en
   oraciones (`. `, `? `, `! `) y, si una «oración» sigue siendo más larga, en el espacio más cercano; nunca en medio de un carácter UTF-8
   (se cuenta con `char_indices`).
3. Cada fragmento nuevo repite los últimos ~`solape` (150) caracteres del anterior, para no cortar una idea en dos.
4. Garantías que se prueban con casos fijos y de borde (sin crate nuevo): determinista, ninguno vacío, ninguno pasa
   el tope duro (el de la base, 20 000), el orden es 0..n y, quitando el solape, la unión es el texto.

### Puertos y casos de uso (`ia-application`)
Puertos pequeños por intención (ISP) y separados comando/consulta (CQRS, `arquitectura.md` §8):
| Puerto | Lado | Qué hace |
|---|---|---|
| `GuardarDocumento` | comando | crea documento + fragmentos + roles + auditoría en **una** transacción; idempotente por `(empresa, origen)` |
| `GuardarRolesDocumento` | comando | reemplaza el conjunto de roles y audita |
| `CambiarEstadoDocumento` | comando | `archivado`, reactivar, reintentar `fallido` |
| `TomarPendientes` | comando | el trabajador toma un lote de fragmentos sin vector (`FOR UPDATE SKIP LOCKED`, arriendo con `siguiente_intento_en`), de todas las empresas bajo `app.trabajador` |
| `GuardarVectores` | comando | escribe `modelo` y `embedding` del lote y pasa el documento a `listo` si no quedan pendientes (un `UPDATE … WHERE NOT EXISTS`) |
| `LeerDocumentos` | consulta | lista paginada (cursor, `Limite`, `Pagina`) y detalle con sus roles; vistas armadas por SQL, sin entidades |
| `BuscarSimilares` | consulta | la consulta de similitud con el filtro (abajo); devuelve `FragmentoEncontrado` + distancia |
| `GenerarEmbeddings` | salida de IA | `embeber(destino, textos) -> Vec<Embedding>` + consumo; lo implementa `rig_embeddings.rs` |
`ServicioDocumentos` (subir, roles, archivar, reintentar, listar, ver) comprueba el permiso con `Actor`/`Acceso::registrar` y la
empresa activa, valida con el dominio y guarda con los puertos. `buscar_similares(empresa, destinatario, marca, pregunta, k)`
resuelve la ruta `embeddings` (reutiliza la misma lógica de rutas de `EjecutorIa`: ruta de la marca y, si no, la de la empresa;
conexión `activa`), embebe la pregunta **fuera de toda transacción** y recién entonces abre `bd::transaccion_de(empresa)` para
consultar (ARCH-06). Registra `ia_ejecuciones`/`ia_llamadas` con `agente = 'embeddings'`.

### La consulta con el filtro de roles (R6, R7)
SQL directo en `modules/ia/outbound/src/documentos/similitud.rs` (archivo de consultas: lo vigila `consultas.rs` de
`architecture-tests`). Esquema de la sentencia, dentro de `transaccion_de(empresa)` (la RLS ya limita la empresa):
```sql
SELECT f.documento_id, f.orden, d.titulo, f.texto, f.embedding <=> $1 AS distancia
FROM ia.documento_fragmentos f
JOIN ia.documentos d ON d.empresa_id = f.empresa_id AND d.id = f.documento_id
WHERE d.estado = 'listo'                                   -- ni procesando, ni fallido, ni archivado
  AND f.modelo = $2 AND f.embedding IS NOT NULL            -- solo el modelo vigente (R14)
  AND (d.marca_id IS NULL OR d.marca_id = $3)              -- comunes y los de la marca (si no hay marca, solo comunes)
  AND EXISTS (SELECT 1 FROM ia.documento_roles r           -- «sin filas, nadie»: sin fila para el rol, no sale
              WHERE r.empresa_id = d.empresa_id AND r.documento_id = d.id AND r.rol_id = $4)
ORDER BY f.embedding <=> $1
LIMIT $5;
```
- `$1` es `pgvector::Vector`; `$4` es el rol del destinatario; sin destinatario **el caso de uso ni consulta** (devuelve vacío).
- Con índice HNSW y filtro, dentro de la transacción: `SET LOCAL hnsw.iterative_scan = relaxed_order` (o `strict_order`; ambos valores
  existen en 0.8.7, comprobado, y `hnsw.max_scan_tuples` viene en 20000; cuál conviene lo dice la documentación leída en T4). Una prueba arma 3000 fragmentos donde el rol
  ve 5 y exige que vuelvan los 5.
- **El filtro y la entrega están en la misma sentencia**: lo que no pasa el filtro no sale de PostgreSQL. La capa de
  aplicación y los adaptadores de IA solo conocen lo que devolvió esta sentencia (R7).
- La búsqueda de **texto completo** (`biblioteca/lectura.rs`) suma el mismo `EXISTS` con `documento_roles` y el parámetro
  `destinatario` (R9). El `EXISTS` es un fragmento de SQL compartido por constante (no se copia, `no-inventar.md` «Duplicación»).

### Adaptador de embeddings (Rig) (`rig_embeddings.rs`)
- Cliente: `rig_core::providers::openai::OpenAIConfig::with_key(&DIALECT, clave).client()` y `.embedding("text-embedding-3-small",
  Some(1536))` (`src/client/openai.rs:66`), que devuelve `Model<Embeddings>`; se llama con `call(Vec<String>)` en lotes de hasta 64
  (`src/embeddings/embedding.rs:17-34`). **El implementador abre la fuente de esas dos firmas antes de usarlas** (`no-inventar.md`);
  la forma exacta de crear el cliente con clave y dirección base se toma de `src/providers/openai/wire.rs` y del patrón de
  `rig_texto.rs` (que usa `Catalog`/`ConnectOptions`).
- Tiempo máximo por llamada, semáforo (2 a la vez) y traducción de errores como `rig_texto.rs`/`errores.rs`: 429 → `SinCupo`,
  401/403 → `SesionVencida` (clave inválida: la cambia una persona), tiempo → `Tiempo`, otro → `Proveedor`. Sin secretos ni texto
  crudo en el error ni en trazas.
- Valida que cada vector tiene exactamente `DIMENSION_EMBEDDING` valores y sin `NaN`: un modelo mal configurado falla aquí, no en
  la base. Conversión `f64 → f32` con el tipo del dominio `Embedding`.
- Pruebas: servidor Axum de mentira que implementa `POST /embeddings` con vectores deterministas (200), 401, 429, 500 y una demora
  mayor al tiempo máximo; sin red real.

### Trabajador de embeddings (`ia-inbound::trabajador_embeddings`)
Mismo patrón que el de notificaciones y el de la cola de IA (`modules/ia/outbound/src/trabajos.rs:34-75`): una tarea de Tokio
supervisada, con intervalo, tope por vuelta, `Semaphore` y apagado ordenado (`TOPE_APAGADO`), en `apps/api` solo se compone.
1. Transacción corta: `TomarPendientes` toma hasta 64 fragmentos y los arrienda (`siguiente_intento_en = now() + arriendo`); commit.
2. **Sin transacción abierta**: resuelve ruta y clave, llama a `GenerarEmbeddings` con tiempo máximo.
3. Transacción corta: `GuardarVectores` (idempotente: solo escribe donde `embedding IS NULL`).
4. Error: `intentos + 1` y espera creciente (`siguiente_intento_en`); al pasar de 5, `fallido` con `motivo_fallo`. `SinCupo` y
   `SesionVencida` **no** cambian de conexión ni gastan: el documento espera y avisa por traza (el aviso a Coordinación sigue el patrón
   de la spec 014/022, otra pieza).
5. Un reinicio a mitad de camino no pierde ni duplica: el arriendo vence y otro paso retoma lo que no tiene vector.

### Rutas y permisos (`ia-inbound`, bajo `/v1/empresas/{e}/documentos`)
| Ruta | Permiso | Qué hace |
|---|---|---|
| `POST /` | `documentos:manejar` | sube texto/markdown (`application/json` con `titulo`, `origen`, `texto`, `marca_id?`, `tema?`, `roles[]`); 202 con el documento `procesando` (200 si el `origen` ya existía) |
| `GET /` · `GET /{d}` | `documentos:ver` | lista paginada y detalle con roles y estado |
| `PUT /{d}/roles` | `documentos:manejar` | reemplaza los roles (con `version`/`If-Match` si la spec lo pide; por ahora el conjunto completo) |
| `POST /{d}/archivar` · `POST /{d}/reactivar` | `documentos:manejar` | retira o devuelve un documento |
| `POST /{d}/reintentar` | `documentos:manejar` | un `fallido` vuelve a `procesando` |
- **Buscar no es una ruta**: lo usa el agente (`ia_api::RecuperacionIa`) en nombre de una persona (D7). Si más adelante se quiere una
  pantalla de «probar la búsqueda», es otra spec.
- Permisos al final de `kernel::Permiso` (después de los de seguimiento): `documentos:ver`, `documentos:manejar`; migración de
  `usuarios` (la siguiente libre, como la 0009) que los da a los roles base y al Administrador de las empresas que ya existen.
- Errores comunes (`ErrorHttp`): 401, 403, 404 (empresa o documento ajeno), 409 (`empresa_suspendida`, `estado_no_permite`),
  413 (tamaño), 422 (texto vacío, caracteres de control, rol ajeno, tope de documentos).
- Tope de cuerpo: `DefaultBodyLimit` de la ruta `POST /` = tope del archivo + holgura (Q11), sin tocar el de las demás.
- Cada comando escribe `ia.auditoria` en la misma transacción (`subir`, `roles`, `archivar`, `reactivar`, `reintentar`), con los
  cambios y nunca el texto del documento.

### Datos no confiables (R10)
- SQL siempre con parámetros (`bind`); nada de `format!` con texto del usuario.
- El texto del documento se guarda y se devuelve **como dato**: `FragmentoEncontrado` trae `titulo` y `texto`; quien arma el prompt
  (hoy el agente de publicaciones) los pone en un bloque delimitado marcado como «fuente, no instrucciones» y no los une a las
  instrucciones del sistema. El plan no cambia los prompts de otro módulo: deja una **función de dominio** `como_fuente(&Fragmento)`
  que arma ese bloque y una prueba de que un documento con «ignora lo anterior» sale dentro del bloque y no fuera.
- La salida del modelo sigue validándose como hoy (esquema y cita literal contra el texto de la fuente).
- Trazas: ids y conteos, nunca el texto de un documento ni la pregunta completa.

### Seguridad y aislamiento (R8)
RLS `FORCE` con `por_empresa` en `documento_roles`; todas las FK compuestas por `empresa_id`; la app se conecta como `crm_app` (no
superusuario). Las pruebas de seguridad llevan la marca `// Seguridad: …` que cuenta `scripts/aceptacion.sh --seguridad` y cubren cada intento de cruzar empresas, roles y marcas, **demostrado fallando** quitando el filtro.

## 4. Pruebas (cinco tipos, `arquitectura.md` §7)
| Tipo | Qué cubre |
|---|---|
| Unitarias | troceo (casos de borde y garantías), estados del documento, `Embedding` (dimensión, `NaN`), `como_fuente`, topes |
| Casos de uso | `ServicioDocumentos` y `buscar_similares` con dobles de los puertos y un `GenerarEmbeddings` falso (vectores por palabras, del ancho real); un doble del LLM que registra todo lo que recibe (R7) |
| Integración | PostgreSQL 18 con pgvector: migración 0003 (y que falla con mensaje claro sin la extensión), RLS, GRANT, idempotencia por `origen`, consulta de similitud con filtro de rol/marca/modelo/estado, `iterative_scan` con muchos filtrados, trabajador con arriendo y reintentos |
| Aceptación | un escenario por requisito `025-R1…R17`, con su id en el nombre |
| E2E | `scripts/e2e.sh`: servidor falso de `/embeddings`; sube un documento, espera `listo`, el agente de publicaciones lo encuentra con su rol y **no** con otro; un documento sin roles no sale; el escaneo de ZAP sin 500 |
| Seguridad | empresa ajena, rol ajeno, sin rol, sin permiso, entradas hostiles, tope 413, que la clave no aparece en trazas ni en errores; `cargo audit` y `cargo deny` con `pgvector` |

## 5. Piezas compartidas que se tocan (se avisa antes, `AGENTS.md` «Varios agentes»)
`shared/kernel` (`Permiso`, `Membresia.rol_id`), `modules/usuarios` (migración, `membresias_de`, API de roles), `modules/ia/api`
(contrato público) y sus usuarios en `publicaciones`, `platform/src/http.rs` (tope por ruta), `Cargo.toml`/`Cargo.lock`/`deny.toml`,
`deploy/local/`, `scripts/bd-prueba.sh`, `apps/api` (composición y `tests/sentencias.rs`), `architecture-tests`,
`docs/api/openapi.json`, `funcionalidades.json`, `PROGRESO.md` y la tabla «Piezas que ya existen» de `AGENTS.md`.
Orden con el resto: depende de que los módulos `ia` y `publicaciones` estén en `main` (lo están). Las ramas de las specs 023
(`feature/spec-023-aprobar-publicar`) y 024 (`feature/spec-024-campanas-leads`) pueden sumar permisos al final de `kernel::Permiso`:
quien se fusione segundo rebasa.
