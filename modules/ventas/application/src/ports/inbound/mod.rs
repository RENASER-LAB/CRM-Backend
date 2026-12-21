//! Puertos de entrada: lo que los adaptadores HTTP piden a los casos de uso, con un [`kernel::Actor`], salvo la página de pago
//! ([`PaginaPublica`]), que se abre con el código de su enlace.

mod cobros;
mod comandos;
mod consultas;
mod pagina;

pub use cobros::{AjustesDeCobro, DatosCuenta, DatosYape, ImagenQr, NuevosAjustesDeCobro};
pub use comandos::{
    CambiosProducto, ComandosVentas, DatosEnlace, DatosPago, DatosPagoConCaptura, DatosPedido, DatosProducto,
    DatosReembolso, MontoDelEnlace, Revision,
};
pub use consultas::ConsultasVentas;
pub use pagina::{CapturaDePagina, CapturaPublica, DatosEnlaceDePagina, EnlacesDePagina, PaginaPublica};
