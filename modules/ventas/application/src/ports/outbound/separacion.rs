//! Puerto de salida: cuánto hay que pagar para separar. Ese porcentaje es de `eventos` (`eventos.porcentaje_separacion`), que
//! depende de ventas; por eso ventas lo pregunta por este puerto y `apps/api` lo conecta con la API de eventos (T5).

use kernel::{EmpresaId, ErrorAlmacen};
use std::future::Future;
use ventas_api::PedidoId;

/// El porcentaje de separación de un pedido, de 0 a 100. Sin evento detrás (un pedido de un curso, por ejemplo) no hay
/// separación aparte: `None`, y el pedido se confirma al pagarse completo.
pub trait SeparacionDelPedido: Send + Sync {
    /// El porcentaje del evento del pedido, o `None` si el pedido no es de un evento.
    fn porcentaje(
        &self,
        empresa: EmpresaId,
        pedido: PedidoId,
    ) -> impl Future<Output = Result<Option<u8>, ErrorAlmacen>> + Send;
}
