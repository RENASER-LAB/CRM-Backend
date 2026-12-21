# Fuentes y decisiones de B5

La [024](../024-campanas-landings-leads/spec.md) fija R22, R24, R38, R39 y las respuestas 2 y 5 del dueño. La referencia es `renaser-crm` en `96d36777`. Se contrastaron los detectores de día y las reglas de `Situaciones` y `Sesiones` con el receptor actual. Las [aclaraciones](spec.md#aclaraciones-del-19-de-diciembre) explican la selección de fechas.

## Componentes

La copia oficial instalada bajo `~/.cargo/registry/src/` permite comprobar la API en la versión indicada. Las dos funciones opcionales requieren inclusión explícita en la aprobación de B5. Conservar las versiones de la 024 y del workspace.

| Decisión | Motivo y comprobación |
| --- | --- |
| [Axum 0.8.9](https://docs.rs/axum/0.8.9/axum/extract/struct.Multipart.html) de Tokio, MIT, función `multipart` | Añade `multer`. `src/extract/multipart.rs:108,225` permite leer campos por tramos. El cuerpo directo de B1 sigue disponible. No se escribe un lector propio. |
| [zip 9.9.0](https://docs.rs/crate/zip/9.9.0/features) de zip-rs, MIT, función `deflate-flate2-zlib-rs` | `Cargo.toml:149-152` habilita DEFLATE con flate2 y zlib-rs. `src/read/zip_archive.rs:885` y `src/read/zipfile.rs:129` permiten leer entradas y comprobar rutas. B1 hoy solo permite archivos sin compresión en su lector del kit. Mantener desactivados los valores por defecto. |
| [scraper 0.29.0](https://docs.rs/scraper/0.29.0/scraper/) de rust-scraper, ISC | Ya aprobado para inspeccionar texto, controles y opciones mediante `Html` y `Selector` (`src/html/mod.rs:28`, `src/selector.rs:25`). La salida de esa lectura pierde la representación original si se vuelve a serializar. |
| [lol_html 3.0.3](https://docs.rs/lol_html/3.0.3/lol_html/) de Cloudflare, BSD-3-Clause | Aprobado para insertar atributos y fragmentos en el original. Revisar `src/rewriter/mod.rs:132,307` y comprobar igualdad fuera de las inserciones. |

Validar dependencias resueltas, licencias y auditoría antes de aceptar el cambio. No se amplían permisos de licencias automáticamente. Consultar las fuentes oficiales de [Tokio 1.54.2](https://docs.rs/tokio/1.54.2/tokio/), [SQLx 0.9.1](https://docs.rs/sqlx/0.9.1/sqlx/), [PostgreSQL 18](https://www.postgresql.org/docs/18/ddl-rowsecurity.html), [time 0.3.55](https://docs.rs/time/0.3.55/time/), [sha2 0.11.3](https://docs.rs/sha2/0.11.3/sha2/) y [Rust](https://doc.rust-lang.org/std/io/trait.Read.html) antes de usar sus API.

## Por qué guardar el montaje por separado

Hoy `modules/campanas/application/src/use_cases/vista.rs:40` y `modules/campanas/outbound/src/pixel.rs:65,80` comparan identificadores de archivo para reconocer la aprobación. Reemplazar el original por un HTML transformado invalidaría esas comprobaciones o perdería la fuente. Reutilizar `ajustes` permitiría al editor de B4 cambiar una aprobación. Se propone reservar el campo dedicado que describe el [modelo](data-model.md).
