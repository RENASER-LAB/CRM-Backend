//! Los casos de uso de las invitaciones, partidos por lado: `comandos` invita, reenvía, anula y acepta; `consultas` lista
//! las pendientes. Comparten el error. Viven aparte de los de personas para que cada archivo siga pequeño.

mod comandos;
mod consultas;
mod error;

pub use comandos::ServicioComandosInvitaciones;
pub use consultas::ServicioConsultasInvitaciones;
pub use error::ErrorInvitaciones;
