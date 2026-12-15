//! Puertos de entrada: `comandos` cambia datos y `consultas` solo lee.

mod comandos;
mod consultas;
mod marcas;

pub use comandos::{ComandosEmpresas, CrearEmpresa, EditarEmpresa};
pub use consultas::{ConsultasEmpresas, FiltroEmpresas};
pub use marcas::{ComandosMarcas, ConsultasMarcas, CrearMarca, EditarMarca, FiltroMarcas};
