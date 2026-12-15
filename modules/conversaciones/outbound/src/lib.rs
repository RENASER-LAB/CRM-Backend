//! Adaptadores de salida de chats: PostgreSQL con seguridad por fila (esquema `conversaciones`), uno por lado (`escritura`
//! y `lectura`, sobre el mismo `PgPool`), la cola de salida, y los puentes a los otros módulos por su API pública (empresas,
//! usuarios y contactos), nunca por sus tablas (ARCH-04).

mod asesores;
mod auditoria;
mod contactos;
mod empresas;
mod entrantes;
mod escritura;
mod filas;
mod lectura;
mod reloj;
mod salida;

pub use asesores::AsesoresPorApi;
pub use contactos::ContactosPorApi;
pub use empresas::EmpresasPorApi;
pub use escritura::EscrituraChatsPg;
pub use lectura::LecturaChatsPg;
pub use reloj::RelojDelSistema;

use sqlx::migrate::Migrator;

/// Las migraciones del módulo. Corren después de las de empresas, usuarios y contactos, porque sus tablas apuntan a ellas.
pub fn migraciones() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "conversaciones";
