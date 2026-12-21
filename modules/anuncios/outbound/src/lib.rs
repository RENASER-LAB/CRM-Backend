//! Adaptadores de salida de anuncios: PostgreSQL con seguridad por fila (esquema `anuncios`), uno por lado (`escritura` para los
//! comandos, con su auditoría en la misma transacción, y `lectura` para las vistas), y las consultas a empresas y usuarios por su
//! API pública.

mod auditoria;
mod escritura;
mod graph;
pub use graph::GraphPixel;
mod integracion;
mod lectura;
mod medios;
mod otros_modulos;
mod pixel;

pub use escritura::EscrituraAnunciosPg;
pub use integracion::DestinosMetaPg;
pub use lectura::LecturaAnunciosPg;
pub use otros_modulos::{EmpresasPorApi, MarcasVisiblesDeUsuarios};

use sqlx::migrate::Migrator;

/// Las migraciones del módulo. Corren después de empresas (marcas), usuarios, archivos e integraciones, a los que apuntan sus tablas.
pub fn migraciones() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "anuncios";
