//! Los casos de uso de contactos, partidos por lado: `comandos` valida con el dominio y guarda; `consultas` lee vistas.
//! Comparten el error y la pregunta por el estado de la empresa.

mod acceso;
mod comandos;
mod consultas;
mod error;

pub use comandos::ServicioComandosContactos;
pub use consultas::ServicioConsultasContactos;
pub use error::ErrorContactos;
