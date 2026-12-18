//! Conexiones de IA de cada empresa, rutas por tarea, la cola de trabajos y los adaptadores de modelos (Rig y el puente chatgpt).
//! Adaptadores de salida: SQLx, migraciones y clientes externos.

mod auditoria;
mod biblioteca;
mod conexiones;
mod ejecuciones;
pub mod errores;
mod lectura;
pub mod puente;
mod reloj;
pub mod rig_texto;
mod trabajos;
mod turnos;

pub use biblioteca::{EscrituraBibliotecaPg, LecturaBibliotecaPg};
pub use conexiones::EscrituraConexionesPg;
pub use ejecuciones::EscrituraEjecucionesPg;
pub use errores::ErrorArmado;
pub use lectura::LecturaIaPg;
pub use puente::PuenteImagen;
pub use reloj::RelojDelSistema;
pub use rig_texto::{ConectarModelo, RigTexto, SesionesChatgpt};
pub use trabajos::EscrituraTrabajosPg;
pub use turnos::TurnosEnMemoria;

use sqlx::migrate::Migrator;

/// Las migraciones del módulo. Corren después de las de empresas, porque las tablas apuntan a `empresas.empresas` y a
/// `empresas.marcas`.
pub fn migraciones() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "ia";

/// Las pruebas sin el módulo de campañas solo montan estas migraciones.
pub const ANTES_DE_CAMPANAS: i64 = 5;
