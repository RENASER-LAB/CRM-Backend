//! Casos de uso de seguimiento (leads, oportunidades por etapa, cadencia, tareas, interacciones y el kanban de cada persona),
//! partidos en comandos (cambian datos, pasan por el dominio) y consultas (solo leen y devuelven vistas). No conoce HTTP ni la
//! base (ARCH-01).

pub mod alcance;
pub mod ports;
pub mod use_cases;
pub mod vista;

pub use alcance::Alcance;
pub use ports::inbound::{
    CambiarAsesor, ComandosSeguimiento, ConsultasSeguimiento, CrearOportunidad, FiltroBandeja, FiltroKanban,
    MoverDeEtapa, RegistrarInteraccion,
};
pub use use_cases::{ErrorSeguimiento, ServicioComandosSeguimiento, ServicioConsultasSeguimiento};
pub use vista::{
    AtencionVista, BandejaVista, ColumnaVista, ContactoVista, EmbudoVista, EntradaVista, FichaVista,
    InteraccionVista, LeadVista, OportunidadCreadaVista, OportunidadVista, PasoVista, PestanasVista,
    RendimientoVista, ResumenVista, TareaDeHoyVista, TareaHechaVista, TareaProximaVista, TareaVista,
};
