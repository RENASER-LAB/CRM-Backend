//! Puertos de salida, uno por intención (ISP): escribir, leer y lo que se le pide a otros módulos.

mod encolado;
mod escritura;
mod externos;
mod lectura;

pub use encolado::{ColaDePlantillas, DestinoDePlantilla};
pub use escritura::{
    CargarChat, CargarMensaje, CargarPlantilla, ChatCargado, ColaDeSalida, CuentasDelBot, EntranteAGuardar,
    ErrorGuardar, GuardarCalificacion, GuardarCambio, GuardarCanal, GuardarEntrante, GuardarLectura,
    GuardarLinea, GuardarMensajeDelBot, GuardarNota, GuardarPlantilla, GuardarReenvio, GuardarRespuesta,
    GuardarRespuestaRapida, LineaDelBot, MensajeCargado, MensajeGuardado, NotaGuardada, ReconocerEntrante,
};
pub use externos::{
    ConsultaAsesores, ConsultaEmpresa, ContactoDelChat, ContactosDelChat, ErrorContacto, EstadoEmpresa,
    LeerMarcasVisibles, Reloj,
};
pub use lectura::FiltroLectura;
pub use lectura::{
    FiltroCanales, LeerBandeja, LeerCanales, LeerChat, LeerLineas, LeerPlantillas, LeerRespuestasRapidas,
};
