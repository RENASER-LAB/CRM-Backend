//! Puertos de entrada: `comandos` cambia datos y `consultas` solo lee.

mod comandos;
mod consultas;

pub use comandos::{ComandosEmpresas, CrearEmpresa, EditarEmpresa};
pub use consultas::{ConsultasEmpresas, FiltroEmpresas};
