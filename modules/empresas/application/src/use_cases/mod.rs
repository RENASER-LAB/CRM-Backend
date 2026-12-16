//! Los casos de uso de empresas, partidos por lado: `comandos` valida con el dominio y guarda; `consultas` lee vistas.
//! Comparten el error y la regla de acceso de `error`. Las marcas tienen los suyos en `marcas`.

mod comandos;
mod consultas;
mod error;
mod marcas;

pub use comandos::ServicioComandosEmpresas;
pub use consultas::ServicioConsultasEmpresas;
pub use error::ErrorEmpresas;
pub use marcas::{ServicioComandosMarcas, ServicioConsultasMarcas};
