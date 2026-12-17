//! Los casos de uso de chats, partidos por lado: `comandos` y `recepcion` validan con el dominio y guardan; `consultas` lee vistas.
//! Comparten el error y la pregunta por el estado de la empresa.

mod acceso;
mod administracion;
mod comandos;
mod consultas;
mod encolado;
mod error;
mod recepcion;

pub use administracion::ServicioAdministracionChats;
pub use comandos::ServicioComandosChats;
pub use consultas::ServicioConsultasChats;
pub use error::ErrorChats;
pub use recepcion::ServicioMensajeria;
