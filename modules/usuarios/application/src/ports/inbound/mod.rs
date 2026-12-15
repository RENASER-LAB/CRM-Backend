//! Puertos de entrada: `comandos` cambia datos y `consultas` solo lee.

mod comandos;
mod consultas;

pub use comandos::{AgregarPersona, CambiarPermisos, CambiarRol, ComandosUsuarios};
pub use consultas::{ConsultasUsuarios, FiltroMiembros};
