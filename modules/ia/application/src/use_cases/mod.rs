//! Casos de uso de IA: el ejecutor que implementa `ia_api::ServicioIa`, el servicio de cola que implementa
//! `ia_api::ColaIa`, el de la biblioteca que implementa `ia_api::BibliotecaIa` el de consultas de trabajos que implementa
//! `ia_api::ConsultaTrabajosIa`, los documentos de la biblioteca con su trabajador de vectores y la búsqueda por similitud
//! que implementa `ia_api::RecuperacionIa` (spec 025).

mod biblioteca;
mod cola;
mod consultas;
mod documentos;
mod ejecutor;
mod embeber;
mod recuperacion;
mod rutas;

pub use biblioteca::ServicioBiblioteca;
pub use cola::{ConfigCola, ErrorConfigCola, MARGEN_DEL_ARRIENDO, ServicioColaIa};
pub use consultas::ServicioConsultasTrabajos;
pub use documentos::{
    DatoInvalido, ErrorDocumentos, ServicioComandosDocumentos, ServicioConsultasDocumentos,
};
pub use ejecutor::{EjecutorIa, VectoresDelEjecutor};
pub use embeber::{ConfigEmbeddings, PasoEmbeddings, ServicioEmbeddings, VolverVectores};
pub use recuperacion::ServicioRecuperacion;
