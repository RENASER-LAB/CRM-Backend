//! Los casos de uso de eventos, partidos por lado: los comandos (`evento`, `inscripciones`, `puerta`, `espera` y
//! `recordatorios`) validan con el dominio y guardan; `ofertas_vencidas` es el trabajo que vence ofertas sin que nadie lo
//! pida; `consultas`, `consultas_pagos` y `devoluciones` leen vistas. Comparten el error y la regla de acceso.

mod acceso;
mod cargada;
mod consultas;
mod consultas_pagos;
mod devoluciones;
mod entrada_comandos;
mod entrada_consultas;
mod error;
mod espera;
mod evento;
mod inscripciones;
mod ofertas_vencidas;
mod puerta;
mod recordatorios;

pub use acceso::Entorno;
pub use consultas::ConsultasDeEventos;
pub use consultas_pagos::TOPE_DE_INSCRIPCIONES_REVISADAS;
pub use error::ErrorDeEventos;
pub use espera::{ComandosDeEspera, MAX_OFERTAS_POR_PASADA};
pub use evento::{ComandosDeEventos, DatosDeEvento};
pub use inscripciones::{ComandosDeInscripciones, DatosDeInscripcion};
pub use ofertas_vencidas::{FECHAS_POR_PASADA, PasadaDeOfertas, TrabajoDeOfertas};
pub use puerta::{CheckinHecho, ComandosDePuerta};
pub use recordatorios::ComandosDeRecordatorios;
