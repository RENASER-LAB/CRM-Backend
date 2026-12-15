//! Los casos de uso de empresas, partidos por lado: `comandos` valida con el dominio y guarda; `consultas` lee vistas.
//! Comparten el error y la regla de acceso de `error`.

mod comandos;
mod consultas;
mod error;

pub use comandos::ServicioComandosEmpresas;
pub use consultas::ServicioConsultasEmpresas;
pub use error::ErrorEmpresas;
