//! Casos de uso de ventas (productos, pedidos, enlaces de pago, pagos con captura, reembolsos y el cobro que se calcula),
//! partidos en comandos (cambian datos, pasan por el dominio) y consultas (solo leen y devuelven vistas). No conoce HTTP ni
//! la base (ARCH-01).

pub mod ports;
pub mod use_cases;
pub mod vista;

pub use ports::inbound::{
    AjustesDeCobro, CambiosProducto, CapturaDePagina, CapturaPublica, ComandosVentas, ConsultasVentas,
    DatosCuenta, DatosEnlace, DatosEnlaceDePagina, DatosPago, DatosPagoConCaptura, DatosPedido,
    DatosProducto, DatosReembolso, DatosYape, EnlacesDePagina, ImagenQr, MontoDelEnlace,
    NuevosAjustesDeCobro, PaginaPublica, Revision,
};
pub use use_cases::{
    ErrorServicioVentas, ServicioAjustesDeCobro, ServicioCapturasDePagina, ServicioComandosVentas,
    ServicioConsultasVentas, ServicioEnlacesDePagina, ServicioListasVentas, ServicioPaginaDePago,
    armar_pedido, armar_producto_de_evento,
};
pub use ventas_domain::{ErrorVentas, MAX_BYTES_CAPTURA};
pub use vista::{
    AjustesDeCobroVista, CapturaVista, CuentaDeAjustes, CuentaVista, EnlaceVista, PaginaVista, PagoVista,
    PedidoVista, ProductoVista, ReembolsoVista, YapeVista,
};
