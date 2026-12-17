//! Dominio de chats: la conversación con sus estados y transiciones, la ventana de 24 h, los valores validados y los
//! cursores de la bandeja. No conoce HTTP, base de datos ni runtime, y no obtiene la hora por su cuenta (ARCH-01, ARCH-05).

mod administracion;
mod busqueda;
mod canales;
mod conversacion;
mod cursor;
mod encolado;
mod error;
mod estados;
mod mensajes;
mod valores;

pub use administracion::{
    CambiosLinea, CambiosPlantilla, CambiosRespuesta, MAXIMO_USOS, NuevaLinea, NuevaPlantilla, NuevaRespuesta,
};
pub use busqueda::{Busqueda, CON_TILDE, MAXIMO_BUSQUEDA, SIN_TILDE, normalizar};
pub use canales::{CambiosCanal, NuevoCanal};
pub use conversacion::{
    Accion, Cambio, Conversacion, DatosConversacion, VENTANA, ventana_abierta,
};
pub use cursor::{CursorBandeja, CursorInvalido, CursorMensajes};
pub use encolado::{MAXIMO_VARIABLES, PlantillaAEnviar};
pub use error::{ErrorChat, ErrorDato};
pub use estados::{
    AutorMensaje, CategoriaDePlantilla, DestinoPase, EstadoConversacion, EstadoDeCanal, EstadoEntrega,
    EstadoMeta, MotivoCierre, RedSocial, Seccion, Tema, TipoMensaje,
};
pub use mensajes::{
    ADELANTO_TOLERADO, MensajeDelEquipo, MensajeNuevo, NuevoPase, Plantilla, Saliente,
};
pub use valores::{
    ClaveDeEncolado, CuerpoDePlantilla, IdExterno, IdiomaDePlantilla,
    NombreDeCanal, NombreDeLinea, NombreDePlantilla, Nota, NotaDePase,
    TelefonoDeLinea, TextoDeRespuesta, TextoMensaje, TituloDeRespuesta, UsoDeLinea, VariableDePlantilla,
};
