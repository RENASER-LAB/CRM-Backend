//! Puertos de salida, partidos por lado y por intención (ISP). `escritura` es de los comandos y `lectura` de las
//! consultas: una consulta nunca usa uno de `escritura`. Los implementa `empresas-outbound` con PostgreSQL y, en las
//! pruebas, un doble en memoria con el mismo contrato (LSP).

mod escritura;
mod lectura;
mod marcas;

pub use escritura::{CargarEmpresa, ErrorGuardar, GuardarEmpresa};
pub use lectura::LeerEmpresas;
pub use marcas::{CargarMarca, ErrorGuardarMarca, GuardarMarca, LeerMarcas};
