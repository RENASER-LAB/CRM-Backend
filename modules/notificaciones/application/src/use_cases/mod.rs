//! Los casos de uso de notificaciones: `comandos` redacta y encola; `cola` procesa lo encolado.

mod cola;
mod comandos;
mod plantillas;

pub use cola::{ConfigCola, ServicioCola};
pub use comandos::ServicioComandosNotificaciones;
