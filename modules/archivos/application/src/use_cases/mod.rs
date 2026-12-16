//! Los casos de uso de archivos: `comandos` guarda sin duplicar y `consultas` lee.

mod comandos;
mod consultas;

pub use comandos::{Guardado, ServicioComandosArchivos};
pub use consultas::ServicioConsultasArchivos;
