//! Adaptadores de salida de notificaciones: la cola en PostgreSQL con seguridad por fila (esquema `notificaciones`).

mod envios;
mod filas;

pub use envios::EnviosPg;

use sqlx::migrate::Migrator;

/// Las migraciones del módulo. Corren después de las de empresas, porque la tabla apunta a `empresas.empresas`.
pub fn migraciones() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "notificaciones";
