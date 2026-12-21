//! Adaptadores de salida de campañas: PostgreSQL con seguridad por fila (esquema `campanas`), uno por lado (`escritura`, con la
//! regla de preguntas bajo el candado y la auditoría en la misma transacción, y `lectura`, con la política de lectura por código
//! para lo público), el reloj y el azar del sistema, y las consultas a empresas, usuarios, ventas, anuncios y archivos por su API.

mod auditoria;
mod entorno;
mod escritura;
mod filas;
mod historial;
mod lectura;
mod otros_modulos;

pub use entorno::EntornoDelSistema;
pub use escritura::EscrituraCampanasPg;
pub use lectura::LecturaCampanasPg;
pub use otros_modulos::{
    AnunciosPorApi, ArchivosPorApi, AtribucionPorApi, EmpresasPorApi, MarcasVisiblesDeUsuarios,
    ProductosPorApi,
};

use sqlx::migrate::Migrator;

/// Las migraciones del módulo. Corren después de empresas, usuarios, archivos, ventas, eventos y anuncios.
pub fn migraciones() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "campanas";

mod subida;
pub use subida::validar_subida;
mod paquete;
pub use paquete::recurso_web;

mod pixel;
pub use pixel::{PaginasPixelPg, PixelPorApi};

mod lectura_disenos;
pub use lectura_disenos::HistorialPg;
mod inspeccion;
pub use inspeccion::analizar;
mod montaje;
pub use montaje::montar;
