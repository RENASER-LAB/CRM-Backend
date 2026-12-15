//! Puertos de salida, uno por intención (ISP): escribir, leer y lo que se le pide a otros módulos.

mod escritura;
mod externos;
mod lectura;

pub use escritura::{
    CargarChat, CargarPlantilla, ChatCargado, ColaDeSalida, EntranteAGuardar, ErrorGuardar,
    GuardarCalificacion, GuardarCambio, GuardarEntrante, GuardarMensajeDelBot, GuardarNota, GuardarRespuesta,
    MensajeGuardado, NotaGuardada, ReconocerEntrante, Reconocido,
};
pub use externos::{
    ConsultaAsesores, ConsultaEmpresa, ContactoDelChat, ContactosDelChat, ErrorContacto, EstadoEmpresa, Reloj,
};
pub use lectura::{FiltroLectura, LeerBandeja, LeerChat, LeerLineas, LeerPlantillas, LeerRespuestasRapidas};
