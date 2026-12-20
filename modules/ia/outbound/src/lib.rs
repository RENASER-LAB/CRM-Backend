//! Conexiones de IA de cada empresa, rutas por tarea, la cola de trabajos y los adaptadores de modelos (Rig y el puente chatgpt).
//! Adaptadores de salida: SQLx, migraciones y clientes externos. Desde la spec 025, también los documentos con sus vectores
//! (pgvector) y el adaptador de embeddings de Rig.

/// El filtro «sin filas, nadie» (spec 025, 025-R7): solo pasa un documento `d` que se entrega al rol del parámetro dado.
/// Lo comparten la búsqueda de texto completo (`biblioteca::lectura`) y la de similitud (`documentos::lectura`), así las dos
/// filtran igual y dentro de la misma consulta.
macro_rules! solo_para_el_rol {
    ($parametro:literal) => {
        concat!(
            "EXISTS (SELECT 1 FROM ia.documento_roles r WHERE r.empresa_id = d.empresa_id AND r.documento_id = d.id \
             AND r.rol_id = ",
            $parametro,
            ")"
        )
    };
}

mod auditoria;
mod biblioteca;
mod conexiones;
mod documentos;
mod ejecuciones;
pub mod errores;
mod lectura;
mod otros_modulos;
pub mod puente;
mod reloj;
pub mod rig_embeddings;
pub mod rig_texto;
mod trabajos;
mod turnos;

pub use biblioteca::{EscrituraBibliotecaPg, LecturaBibliotecaPg};
pub use conexiones::EscrituraConexionesPg;
pub use documentos::DocumentosPg;
pub use ejecuciones::EscrituraEjecucionesPg;
pub use errores::ErrorArmado;
pub use lectura::LecturaIaPg;
pub use otros_modulos::{EmpresasPorApi, RolesPorApi};
pub use puente::PuenteImagen;
pub use reloj::RelojDelSistema;
pub use rig_embeddings::{ClavesApi, RigEmbeddings};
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
pub const ANTES_DE_CAMPANAS: i64 = 6;
