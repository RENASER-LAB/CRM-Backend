//! Puertos de entrada: lo que los adaptadores HTTP piden a los casos de uso, siempre con un [`kernel::Actor`].

mod comandos;
mod consultas;

pub use comandos::{
    CambiosProducto, ComandosVentas, DatosEnlace, DatosPago, DatosPagoConCaptura, DatosPedido, DatosProducto,
    DatosReembolso, MontoDelEnlace, Revision,
};
pub use consultas::ConsultasVentas;
