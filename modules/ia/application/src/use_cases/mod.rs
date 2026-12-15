//! Casos de uso de IA: el ejecutor que implementa `ia_api::ServicioIa` y el servicio de cola que implementa
//! `ia_api::ColaIa`.

mod cola;
mod ejecutor;
mod rutas;

pub use cola::{ConfigCola, ErrorConfigCola, MARGEN_DEL_ARRIENDO, ServicioColaIa};
pub use ejecutor::EjecutorIa;
