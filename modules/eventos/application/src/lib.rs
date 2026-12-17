//! Casos de uso de eventos (crear evento, inscribir, check-in, lista de espera y recordatorios), partidos en comandos (pasan por
//! el dominio y guardan) y consultas (solo leen y devuelven vistas). No conoce HTTP ni la base (ARCH-01): todo lo que
//! necesita lo pide por puertos de salida, y lo que debe ser todo o nada es un solo método de esos puertos.

mod armar;
mod cola;
pub mod ports;
pub mod use_cases;
pub mod vista;

pub use eventos_domain::{Cupos, ErrorEventos, Modalidad, NuevaFecha};
pub use ports::inbound::*;
pub use ports::outbound::*;
pub use use_cases::*;
pub use vista::*;
