//! Casos de uso de ventas (productos, pedidos, enlaces de pago, pagos con captura, reembolsos y el cobro que se calcula),
//! partidos en comandos (cambian datos, pasan por el dominio) y consultas (solo leen y devuelven vistas). No conoce HTTP ni
//! la base (ARCH-01).

pub mod ports;
pub mod use_cases;
pub mod vista;

pub use ports::inbound::{
    CambiosProducto, CapturaDePagina, CapturaPublica, ComandosVentas, ConsultasVentas, DatosEnlace,
    DatosEnlaceDePagina, DatosPago, DatosPagoConCaptura, DatosPedido, DatosProducto, DatosReembolso,
    EnlacesDePagina, MontoDelEnlace, PaginaPublica, Revision,
};
pub use use_cases::{
    ErrorServicioVentas, ServicioCapturasDePagina, ServicioComandosVentas, ServicioConsultasVentas,
    ServicioEnlacesDePagina, ServicioListasVentas, ServicioPaginaDePago, armar_pedido,
    armar_producto_de_evento,
};
pub use ventas_domain::{ErrorVentas, MAX_BYTES_CAPTURA};
pub use vista::{
    CapturaVista, CuentaVista, EnlaceVista, PaginaVista, PagoVista, PedidoVista, ProductoVista,
    ReembolsoVista, YapeVista,
};
