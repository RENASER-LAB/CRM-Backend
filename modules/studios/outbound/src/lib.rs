//! Adaptadores de salida de Studios: el registro en PostgreSQL con seguridad por fila (esquema `studios`), con su auditoría en la
//! misma transacción, la cola del trabajador, el disco (carpetas de entrada y de salida) y los puentes a empresas y usuarios.
//! Cada adaptador implementa un puerto de `studios-application`; `apps/api` los conecta (ARCH-01). Los pasos lentos (montaje,
//! transcripción, agente) los pone otra pieza (T2) en sus propias carpetas.

pub mod agente;
mod auditoria;
mod carpetas;
mod cola;
mod filas;
mod lectura;
mod materiales;
pub mod montaje;
mod otros_modulos;
mod perfiles;
mod planes;
mod producciones;
pub mod skills;
pub mod transcripcion;

pub use carpetas::CarpetasDisco;
pub use cola::ColaProduccionesPg;
pub use lectura::LecturaStudiosPg;
pub use materiales::MaterialesPg;
pub use otros_modulos::{EmpresasActivas, MarcasDeEmpresas, MarcasVisiblesDeUsuarios};
pub use perfiles::PerfilesPg;
pub use planes::PlanesPg;
pub use producciones::EscrituraProduccionesPg;

use sqlx::migrate::Migrator;

/// Las migraciones del módulo. Corren después de las de empresas (marcas), a las que apuntan sus tablas.
pub fn migraciones() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "studios";
