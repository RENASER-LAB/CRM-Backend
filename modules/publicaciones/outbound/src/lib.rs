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
mod imagenes;
mod lectura;
mod otros_modulos;
mod pedidos;
mod prompts;
mod reglas_red;
mod render;
mod salida;

pub use auditoria_pedido::AuditoriaPedidoPg;
pub use cola::ColaPedidosIa;
pub use escritura::EscrituraPublicacionesPg;
pub use fuentes::FuentesDeBiblioteca;
pub use ia::IaAdaptador;
pub use imagenes::ImagenesGuardadas;
pub use lectura::LecturaPublicacionesPg;
pub use otros_modulos::{
    ActoresDeUsuarios, AvisoPorTraza, EmpresasActivas, ImagenesEnArchivos, MarcasDeEmpresas,
    MarcasVisiblesDeUsuarios,
};
pub use pedidos::PedidosDeIa;
pub use prompts::PromptsEmbebidos;
pub use reglas_red::ReglasRedPg;
pub use render::{ReintentoRender, RenderHttp};
pub use salida::{
    CanalesDeChats, ColaSalidasPg, EscrituraSalidaPg, Falla, LecturaSalidasPg, RedSimulada, ZONA_POR_DEFECTO,
    fallas_desde_json,
};

use sqlx::migrate::Migrator;

/// Las migraciones del módulo. Corren después de las de empresas (marcas), usuarios, archivos y conversaciones (canales, spec 023),
/// a las que apuntan sus tablas.
pub fn migraciones() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "publicaciones";

/// Con los canales creados se aplican los destinos hasta la 0007. La 0008 espera a que existan las campañas.
pub const ANTES_DE_CAMPANAS: i64 = 7;
