//! Los casos de uso de eventos, partidos por lado: los comandos (`evento`, `inscripciones`, `puerta`, `espera` y
//! `recordatorios`) validan con el dominio y guardan; `consultas` lee vistas. Comparten el error y la regla de acceso.

mod acceso;
mod cargada;
mod consultas;
mod error;
mod espera;
mod evento;
mod inscripciones;
mod puerta;
mod recordatorios;

pub use acceso::Entorno;
pub use consultas::ConsultasDeEventos;
pub use error::ErrorDeEventos;
pub use espera::{ComandosDeEspera, MAX_OFERTAS_POR_PASADA};
pub use evento::{ComandosDeEventos, DatosDeEvento};
pub use inscripciones::{ComandosDeInscripciones, DatosDeInscripcion};
pub use puerta::{CheckinHecho, ComandosDePuerta};
pub use recordatorios::ComandosDeRecordatorios;
