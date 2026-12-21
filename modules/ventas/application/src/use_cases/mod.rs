//! Casos de uso de ventas, partidos en comandos (cambian datos, pasan por el dominio) y consultas (solo leen).

mod acceso;
mod armado;
mod capturas;
mod cobros;
mod comandos;
mod consultas;
mod error;
mod listas;
mod pagina;
mod pagos;
mod pedidos;
mod productos;
mod reembolsos;
mod visibilidad;

pub use armado::{armar_pedido, armar_producto_de_evento};
pub use cobros::ServicioAjustesDeCobro;
pub use comandos::ServicioComandosVentas;
pub use consultas::ServicioConsultasVentas;
pub use error::ErrorServicioVentas;
pub use listas::ServicioListasVentas;
pub use pagina::{ServicioCapturasDePagina, ServicioEnlacesDePagina, ServicioPaginaDePago};
