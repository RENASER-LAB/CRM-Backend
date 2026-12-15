//! Puertos de salida, partidos por intención (ISP): guardar y llevar la cola en la base, y mandar el correo. Los
//! implementan `notificaciones-outbound` (PostgreSQL y SMTP); en las pruebas, dobles con el mismo contrato (LSP).

mod correo;
mod escritura;

pub use correo::EnviarCorreo;
pub use escritura::{ColaDeEnvios, GuardarEnvio};
