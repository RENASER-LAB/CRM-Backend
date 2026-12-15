//! Casos de uso de IA: el ejecutor que implementa `ia_api::ServicioIa`, el servicio de cola que implementa
//! `ia_api::ColaIa` y el de la biblioteca que implementa `ia_api::BibliotecaIa`.

mod biblioteca;
mod cola;
mod ejecutor;
mod rutas;

pub use biblioteca::ServicioBiblioteca;
pub use cola::{ConfigCola, ErrorConfigCola, MARGEN_DEL_ARRIENDO, ServicioColaIa};
pub use ejecutor::EjecutorIa;
