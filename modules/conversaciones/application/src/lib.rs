//! Casos de uso de chats (bandeja, respuestas, pases y recepción de mensajes), partidos en comandos (cambian datos, pasan por el
//! dominio) y consultas (solo leen y devuelven vistas). No conoce HTTP ni la base (ARCH-01).

mod entrega;
pub mod ports;
pub mod use_cases;
pub mod vista;

pub use conversaciones_domain::ErrorChat;
pub use entrega::{a_la_api, al_dominio, codigo_de_entrega};
pub use ports::inbound::{
    AdministrarChats, Anotar, CambiarCanal, CambiarLinea, CambiarPlantilla, CambiarRespuesta, ComandosChats,
    ConsultasChats, DatosCanal, DatosLinea, DatosPlantilla, DatosRespuesta, EntranteDeContacto,
    FiltroBandeja, FiltroDeCanales, PasarChat, RecibirMensajes, ResolverChat, ResponderChat, VerChat,
};
pub use use_cases::{
    ErrorChats, ServicioAdministracionChats, ServicioComandosChats, ServicioConsultasChats,
    ServicioMensajeria,
};
pub use vista::{
    AsesorVista, CanalVista, ChatDetalleVista, ChatEstadoVista, ChatResumenVista, EntranteRegistrado,
    LineaVista, MensajeVista, NotaVista, PaseVista, PlantillaVista, RespuestaRapidaVista,
};
