//! Adaptadores de salida de notificaciones: la cola en PostgreSQL con seguridad por fila (esquema `notificaciones`) y el
//! envío por SMTP con `lettre`, el único lugar que lo conoce.

mod config_smtp;
mod envios;
mod filas;
mod smtp;

pub use config_smtp::{ConfigSmtp, DatosSmtp, ErrorConfigSmtp, ModoSmtp};
pub use envios::{EnviosPg, MOTIVO_DATO_ROTO};
pub use smtp::CorreoSmtp;

use sqlx::migrate::Migrator;

/// Las migraciones del módulo. Corren después de las de empresas, porque la tabla apunta a `empresas.empresas`.
pub fn migraciones() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "notificaciones";
