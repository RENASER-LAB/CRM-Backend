//! Casos de uso de ventas (productos, pedidos, enlaces de pago, pagos con captura, reembolsos y el cobro que se calcula),
//! partidos en comandos (cambian datos, pasan por el dominio) y consultas (solo leen y devuelven vistas). No conoce HTTP ni
//! la base (ARCH-01).

pub mod ports;
pub mod use_cases;
pub mod vista;

pub use ports::inbound::{
    CambiosProducto, ComandosVentas, DatosEnlace, DatosPago, DatosPedido, DatosProducto, DatosReembolso,
    MontoDelEnlace, Revision,
};
pub use use_cases::{
    ErrorServicioVentas, ServicioComandosVentas, ServicioConsultasVentas, armar_pedido,
    armar_producto_de_evento,
};
pub use vista::{EnlaceVista, PagoVista, PedidoVista, ProductoVista, ReembolsoVista};
