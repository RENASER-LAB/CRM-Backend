//! Puerto de salida: cuánto hay que pagar para separar. Ese porcentaje es de `eventos` (`eventos.porcentaje_separacion`), que
//! depende de ventas; por eso ventas lo pregunta por este puerto y `apps/api` lo conecta con la API de eventos (T5).

use kernel::{EmpresaId, ErrorAlmacen};
use std::future::Future;
use ventas_api::ItemPedidoId;

/// El porcentaje de separación de un pedido, de 0 a 100, dado por los ítems del pedido (eventos solo conoce ítems: cada
/// inscripción cita el suyo). Sin evento detrás (un pedido de un curso, por ejemplo) no hay separación aparte: `None`, y el pedido
/// se confirma al pagarse completo.
pub trait SeparacionDelPedido: Send + Sync {
    /// El porcentaje del evento al que pertenecen esos ítems, o `None` si no son de un evento.
    fn porcentaje(
        &self,
        empresa: EmpresaId,
        items: &[ItemPedidoId],
    ) -> impl Future<Output = Result<Option<u8>, ErrorAlmacen>> + Send;
}
