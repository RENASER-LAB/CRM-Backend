//! Puertos de salida de marcas, partidos por lado: `escritura` es de los comandos y `lectura` de las consultas.

mod escritura;
mod lectura;

pub use escritura::{CargarMarca, ErrorGuardarMarca, GuardarMarca};
pub use lectura::LeerMarcas;
