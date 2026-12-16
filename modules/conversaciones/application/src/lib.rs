//! Casos de uso de chats (bandeja, respuestas, pases y el bot externo), partidos en comandos (cambian datos, pasan por el
//! dominio) y consultas (solo leen y devuelven vistas). No conoce HTTP ni la base (ARCH-01).

mod entrega;
pub mod ports;
pub mod use_cases;
pub mod vista;

pub use conversaciones_domain::ErrorChat;
pub use entrega::{a_la_api, al_dominio, codigo_de_entrega};
pub use ports::inbound::{
    AdministrarChats, Anotar, CambiarLinea, CambiarPlantilla, CambiarRespuesta, ComandosBot, ComandosChats,
    ConsultasChats, DatosLinea, DatosPlantilla, DatosRespuesta, EntranteDelBot, FiltroBandeja, MensajeDelBot,
    PasarChat, PedirPaseDelBot, ResolverChat, ResponderChat, VerChat,
};
pub use use_cases::{
    ErrorChats, ServicioAdministracionChats, ServicioComandosBot, ServicioComandosChats,
    ServicioConsultasChats,
};
pub use vista::{
    AsesorVista, CalificacionVista, ChatDetalleVista, ChatEstadoVista, ChatResumenVista, EntranteRegistrado,
    LineaVista, MensajeVista, NotaVista, PaseVista, PlantillaVista, RespuestaRapidaVista,
};
