//! Puertos de entrada: lo que los adaptadores HTTP piden a los casos de uso, siempre con un [`kernel::Actor`].

mod comandos;

pub use comandos::{
    CambiosProducto, ComandosVentas, DatosEnlace, DatosPago, DatosPedido, DatosProducto, DatosReembolso,
    MontoDelEnlace, Revision,
};
