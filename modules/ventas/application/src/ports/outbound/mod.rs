//! Puertos de salida, partidos por lado y por intención (ISP). `escritura` es de los comandos, `lectura` de las consultas (una
//! consulta nunca usa uno de `escritura`); `empresa`, `reloj` y `separacion` son de ambos lados. Los implementa
//! `ventas-outbound`; en las pruebas, un doble en memoria con el mismo contrato (LSP).

mod empresa;
mod escritura;
mod lectura;
mod reloj;
mod separacion;

pub use empresa::{ConsultaEmpresa, EstadoEmpresa};
pub use escritura::{
    ActualizarPedido, AlmacenVentas, Cambio, CargarProductos, CrearPedido, ErrorGuardar, GuardarProducto,
    Objetivo, PedidoCargado, PedidoGuardado, PedidoPorGuardar, ProductoCargado, ReembolsoCargado,
    ResolverPedido,
};
pub use lectura::{
    CifrasDeCobro, LeerCobros, LeerCompras, LeerProductos, PagoDeCifras, PreguntaDeCompra, ProductoDeLista,
};
pub use reloj::Reloj;
pub use separacion::SeparacionDelPedido;
