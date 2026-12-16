//! Puertos de salida: lo de escribir (calcular la huella, guardar el registro y los bytes) y lo de leer (el registro y
//! los bytes). Los implementan `archivos-outbound` (PostgreSQL y disco local); en las pruebas, dobles con el mismo
//! contrato (LSP). Cambiar el disco por S3 o R2 es otro adaptador de los dos puertos de bytes.

mod escritura;
mod lectura;

pub use escritura::{CalcularHuella, ErrorGuardar, GuardarBytes, GuardarRegistro, Registrado};
pub use lectura::{LeerBytes, LeerRegistro};
