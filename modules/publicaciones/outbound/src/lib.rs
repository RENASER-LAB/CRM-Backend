//! Adaptadores de salida de publicaciones: el registro en PostgreSQL con seguridad por fila (esquema `publicaciones`), con su
//! auditoría en la misma transacción, y las reglas por red. Cada adaptador implementa un puerto de `publicaciones-application`; `apps/api` los
//! conecta (ARCH-01).

mod auditoria;
mod carga;
mod escritura;
mod filas;
mod lectura;
mod prompts;
mod reglas_red;
mod render;

pub use escritura::EscrituraPublicacionesPg;
pub use lectura::LecturaPublicacionesPg;
pub use prompts::PromptsEmbebidos;
pub use reglas_red::ReglasRedPg;
pub use render::{ReintentoRender, RenderHttp};

use sqlx::migrate::Migrator;

/// Las migraciones del módulo. Corren después de las de empresas (marcas) y de archivos, a las que apuntan sus tablas.
pub fn migraciones() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "publicaciones";
