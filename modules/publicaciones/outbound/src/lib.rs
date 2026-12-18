//! Adaptadores de salida de publicaciones: el registro en PostgreSQL con seguridad por fila (esquema `publicaciones`), con su
//! auditoría en la misma transacción, y las reglas por red. Cada adaptador implementa un puerto de `publicaciones-application`; `apps/api` los
//! conecta (ARCH-01).

mod auditoria;
mod auditoria_pedido;
mod carga;
mod cola;
mod escritura;
mod filas;
mod fuentes;
mod ia;
mod lectura;
mod otros_modulos;
mod pedidos;
mod prompts;
mod reglas_red;
mod render;

pub use auditoria_pedido::AuditoriaPedidoPg;
pub use cola::ColaPedidosIa;
pub use escritura::EscrituraPublicacionesPg;
pub use fuentes::FuentesDeBiblioteca;
pub use ia::IaAdaptador;
pub use lectura::LecturaPublicacionesPg;
pub use otros_modulos::{
    ActoresDeUsuarios, AvisoPorTraza, EmpresasActivas, ImagenesEnArchivos, MarcasDeEmpresas,
    MarcasVisiblesDeUsuarios,
};
pub use pedidos::PedidosDeIa;
pub use prompts::PromptsEmbebidos;
pub use reglas_red::ReglasRedPg;
pub use render::{ReintentoRender, RenderHttp};

use sqlx::migrate::Migrator;

/// Las migraciones del módulo. Corren después de las de empresas (marcas) y de archivos, a las que apuntan sus tablas.
pub fn migraciones() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "publicaciones";

/// Hasta la 0005 basta para seguimiento. La 0007 de la 023 requiere canales y la 0008 requiere campañas.
pub const ANTES_DE_CAMPANAS: i64 = 5;
