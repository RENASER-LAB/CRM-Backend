//! Puertos de entrada, uno por lado: comandos del equipo, consultas del equipo y recepción de mensajes.

mod administracion;
mod comandos;
mod consultas;
mod recepcion;

pub use administracion::{
    AdministrarChats, CambiarCanal, CambiarLinea, CambiarPlantilla, CambiarRespuesta, DatosCanal, DatosLinea,
    DatosPlantilla, DatosRespuesta,
};
pub use comandos::{Anotar, ComandosChats, PasarChat, ResolverChat, ResponderChat};
pub use consultas::{ConsultasChats, FiltroBandeja, FiltroDeCanales, VerChat};
pub use recepcion::{EntranteDeContacto, RecibirMensajes};
