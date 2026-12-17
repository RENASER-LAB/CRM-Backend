//! Puertos de salida, partidos por lado y por intención (ISP). `escritura` es de los comandos, `lectura` de las
//! consultas (una consulta nunca usa uno de `escritura`) y `empresa` de los dos. Los implementa `contactos-outbound`; en
//! las pruebas, un doble en memoria con el mismo contrato (LSP).

mod empresa;
mod escritura;
mod lectura;

pub use empresa::{ConsultaEmpresa, EstadoEmpresa};
pub use escritura::{
    ErrorAceptar, ErrorGuardar, GuardarAceptacionDeLanding, GuardarConsentimiento, GuardarContacto,
    GuardarIdentidad,
};
pub use lectura::{LeerContactos, LeerResumenContacto};
