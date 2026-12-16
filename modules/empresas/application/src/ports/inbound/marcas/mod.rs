//! Puertos de entrada de marcas: `comandos` cambia datos y `consultas` solo lee.

mod comandos;
mod consultas;

pub use comandos::{ComandosMarcas, CrearMarca, EditarMarca};
pub use consultas::{ConsultasMarcas, FiltroMarcas};
