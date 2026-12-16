//! Puertos de entrada: `comandos` cambia datos y `consultas` solo lee.

mod comandos;
mod consultas;

pub use comandos::{
    AgregarIdentidad, ComandosContactos, CrearContacto, EditarContacto, RegistrarConsentimiento,
};
pub use consultas::{ConsultasContactos, FiltroContactos};
