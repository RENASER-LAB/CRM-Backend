//! Dominio de ventas: el dinero (`Monto`), el pedido con sus ítems, el pago, el cobro que se calcula (pagado, saldo, estado,
//! etapa y excepción) y el reembolso, con sus transiciones. No conoce HTTP, base de datos ni runtime (ARCH-01) y no lee la
//! hora: la recibe como dato (ARCH-05). Porta las reglas de cobro de `src/modulos/pagos/reglas.ts` del frontend (spec 020, T1).

mod captura;
mod cobro;
mod enlace;
mod error;
mod excepciones;
mod medios;
mod monto;
mod neto;
mod pagina;
mod pago;
mod pedido;
mod producto;
#[cfg(test)]
mod pruebas;
mod reembolso;

pub use captura::{Captura, MAX_BYTES_CAPTURA, TipoCaptura};
pub use cobro::{Cobro, EstadoCobro, EtapaCobranza, Separacion};
pub use enlace::{EnlacePago, MAX_URL};
pub use error::ErrorVentas;
pub use excepciones::{Excepcion, PagoNeto, excepcion_de, excepcion_de_anulado};
pub use medios::{CuentaBancaria, CuentaYape, DatosDeCobro, MAX_CUENTAS, MAX_TEXTO_COBRO, MedioCobro};
pub use monto::{MAX_CENTIMOS, Moneda, Monto};
pub use pagina::{CodigoDePago, EstadoPagina, LARGO_CODIGO, PaginaDePago, SituacionDelEnlace};
pub use pago::{EstadoPago, Pago, PagoGuardado, Via};
pub use pedido::{EstadoPedido, ItemPedido, Pedido};
pub use producto::{EstadoProducto, MAX_NOMBRE, Producto, TipoProducto};
pub use reembolso::{MAX_MOTIVO, Rechazo, Reembolso};
