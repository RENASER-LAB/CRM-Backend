//! Adaptadores de salida de archivos: el registro en PostgreSQL con seguridad por fila (esquema `archivos`), la huella
//! SHA-256 que calcula la propia base y el almacén de bytes en disco local. El almacén está detrás de dos puertos
//! (`GuardarBytes` y `LeerBytes`): pasar a S3 o R2 es otro adaptador, sin tocar los casos de uso.

mod disco;
mod escritura;
mod filas;
mod lectura;

pub use disco::AlmacenEnDisco;
pub use escritura::EscrituraArchivosPg;
pub use lectura::LecturaArchivosPg;

use sqlx::migrate::Migrator;

/// Las migraciones del módulo. Corren después de las de empresas, porque la tabla apunta a `empresas.empresas`.
pub fn migraciones() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "archivos";
