//! Casos de uso de Studios: comandos, consultas y el procesador del trabajador.

mod acceso;
mod comandos;
mod consultas;
mod pasos;
mod procesador;

pub use comandos::ServicioComandos;
pub use consultas::ServicioConsultas;
pub use procesador::{Limites, Procesador, ResultadoProcesar};
