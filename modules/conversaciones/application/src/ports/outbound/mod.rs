//! Puertos de salida, uno por intención (ISP): escribir, leer y lo que se le pide a otros módulos.

mod escritura;
mod externos;
mod lectura;

pub use escritura::{
    CargarChat, CargarMensaje, CargarPlantilla, ChatCargado, ColaDeSalida, CuentasDelBot, EntranteAGuardar,
    ErrorGuardar, GuardarCalificacion, GuardarCambio, GuardarEntrante, GuardarLectura, GuardarLinea,
    GuardarMensajeDelBot, GuardarNota, GuardarPlantilla, GuardarReenvio, GuardarRespuesta,
    GuardarRespuestaRapida, LineaDelBot, MensajeCargado, MensajeGuardado, NotaGuardada, ReconocerEntrante,
};
pub use externos::{
    ConsultaAsesores, ConsultaEmpresa, ContactoDelChat, ContactosDelChat, ErrorContacto, EstadoEmpresa,
    LeerMarcasVisibles, Reloj,
};
pub use lectura::{FiltroLectura, LeerBandeja, LeerChat, LeerLineas, LeerPlantillas, LeerRespuestasRapidas};
