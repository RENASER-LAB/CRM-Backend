//! Casos de uso de IA: el ejecutor que implementa `ia_api::ServicioIa`, el servicio de cola que implementa
//! `ia_api::ColaIa`, el de la biblioteca que implementa `ia_api::BibliotecaIa` y el de consultas de trabajos que implementa
//! `ia_api::ConsultaTrabajosIa`.

mod biblioteca;
mod cola;
mod consultas;
mod ejecutor;
mod rutas;

pub use biblioteca::ServicioBiblioteca;
pub use cola::{ConfigCola, ErrorConfigCola, MARGEN_DEL_ARRIENDO, ServicioColaIa};
pub use consultas::ServicioConsultasTrabajos;
pub use ejecutor::EjecutorIa;
