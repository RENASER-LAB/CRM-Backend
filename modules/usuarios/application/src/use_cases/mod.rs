//! Los casos de uso de usuarios, partidos por lado: `comandos` valida con el dominio y guarda; `consultas` lee vistas.
//! Comparten el error y la pregunta por el estado de la empresa.

mod acceso;
mod comandos;
mod consultas;
mod error;
mod invitaciones;
mod marcas;

pub use comandos::ServicioComandosUsuarios;
pub use consultas::ServicioConsultasUsuarios;
pub use error::ErrorUsuarios;
pub use invitaciones::{ErrorInvitaciones, ServicioComandosInvitaciones, ServicioConsultasInvitaciones};
pub use marcas::ServicioComandosMarcasDePersona;
