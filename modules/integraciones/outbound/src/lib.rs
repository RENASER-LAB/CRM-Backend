//! Módulo de integraciones (spec 023, P13): la autorización de cada empresa en Meta o TikTok. Su tabla
//! (`integraciones.integraciones`, la del diseño) es la única del proyecto; anuncios y captación (spec 024) leen de ella la
//! referencia al secreto por `integraciones-api`, con [`CredencialesPg`]. La app todavía no la escribe: conectar cuentas reales es
//! de otra spec (regla «nunca probar en producción»). `apps/api` corre sus migraciones con [`migraciones`].

mod cobros;
mod credenciales;
pub use cobros::CobrosPg;
pub use credenciales::CredencialesPg;

use sqlx::migrate::Migrator;

/// Las migraciones del módulo. Corren después de las de empresas y usuarios, a las que apunta su tabla.
pub fn migraciones() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "integraciones";
