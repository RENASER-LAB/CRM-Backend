//! Adaptadores de salida de usuarios: el repositorio en PostgreSQL (esquema `usuarios`, con seguridad por fila) y la
//! consulta al módulo de empresas por su API pública.

mod empresas;
mod repo;

pub use empresas::EmpresasPorApi;
pub use repo::RepoUsuariosPg;

use sqlx::migrate::Migrator;

/// Las migraciones del módulo. Corren después de las de empresas, porque sus tablas apuntan a `empresas.empresas`.
pub fn migraciones() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "usuarios";
