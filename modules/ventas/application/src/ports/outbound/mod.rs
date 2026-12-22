//! Puertos de salida, partidos por lado y por intención (ISP). `escritura` es de los comandos, `lectura` de las consultas (una
//! consulta nunca usa uno de `escritura`); `empresa`, `reloj` y `separacion` son de ambos lados. Los implementa
//! `ventas-outbound`; en las pruebas, un doble en memoria con el mismo contrato (LSP).

mod captura;
mod empresa;
mod escritura;
mod lectura;
mod marcas;
mod pagina;
mod reloj;
mod separacion;

pub use captura::{AlmacenDeCapturas, CapturaLeida, ErrorCaptura, SinAlmacenDeCapturas};
pub use empresa::{ConsultaEmpresa, EstadoEmpresa};
pub use escritura::{
    ActualizarPedido, AlmacenVentas, Cambio, CargarProductos, CrearPedido, ErrorGuardar, GuardarProducto,
    Objetivo, PedidoCargado, PedidoGuardado, PedidoPorGuardar, ProductoCargado, ReembolsoCargado,
    ResolverPedido,
};
pub use lectura::{
    CifrasDeCobro, ComprobanteDePago, LeerCobros, LeerCompras, LeerComprobantes, LeerProductos,
    LeerReembolsos, PagoDeCifras, PreguntaDeCompra, ProductoDeLista,
};
pub use marcas::LeerMarcasVisibles;
pub use pagina::{
    AlmacenDeCobros, CambioDeCobro, CobroPropio, EnlaceAbierto, LeerDatosDeCobro, LeerEnlacePorCodigo,
    LeerNombreDeMarca, LimiteDelPedido, NuevaPaginaDePago,
};
pub use reloj::Reloj;
pub use separacion::SeparacionDelPedido;
