//! Lo que eventos necesita de ventas DENTRO de su transacción: crear el producto de un evento, cambiar su nombre o precio y crear
//! el pedido de una inscripción, y anularlo al cancelarla. Es infraestructura (recibe la conexión de la transacción abierta), así que vive en este
//! adaptador y no en la API de ventas. `eventos-outbound` no depende de `ventas-outbound`: quien conecta los dos es `apps/api`,
//! que implementa este trait con las funciones de `ventas-outbound` que reciben esa misma conexión. Así crear el evento o
//! inscribir es todo o nada, también con ventas.

use kernel::{Autor, EmpresaId};
use sqlx::PgConnection;
use std::future::Future;
use ventas_api::{
    ErrorVentasApi, ItemPedidoId, NuevoProductoDeEvento, PedidoCreado, PedidoNuevo, ProductoId,
};

/// El cambio del nombre o del precio de un producto, con cómo estaban: ventas lo aplica solo si siguen igual.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CambioDeProducto {
    pub producto: ProductoId,
    /// (antes, nuevo)
    pub nombre: Option<(String, String)>,
    /// (antes, nuevo), en céntimos.
    pub precio_centimos: Option<(i64, i64)>,
}

/// Las operaciones de ventas que corren en la transacción de eventos. Todas dejan su auditoría en ventas en esa misma transacción.
pub trait VentasEnTransaccion: Send + Sync {
    /// Crea el producto de un evento, a la venta.
    fn crear_producto_de_evento(
        &self,
        transaccion: &mut PgConnection,
        empresa: EmpresaId,
        autor: &Autor,
        producto: NuevoProductoDeEvento,
    ) -> impl Future<Output = Result<ProductoId, ErrorVentasApi>> + Send;

    /// Cambia el nombre o el precio de un producto; con otros valores de antes, falla.
    fn cambiar_producto(
        &self,
        transaccion: &mut PgConnection,
        empresa: EmpresaId,
        autor: &Autor,
        cambio: &CambioDeProducto,
    ) -> impl Future<Output = Result<(), ErrorVentasApi>> + Send;

    /// Crea el pedido de una inscripción con sus ítems.
    fn crear_pedido(
        &self,
        transaccion: &mut PgConnection,
        empresa: EmpresaId,
        autor: &Autor,
        pedido: PedidoNuevo,
    ) -> impl Future<Output = Result<PedidoCreado, ErrorVentasApi>> + Send;

    /// Anula el pedido de ese ítem (se canceló su inscripción, aclarado 22); si ya estaba anulado no hace nada.
    fn anular_pedido_del_item(
        &self,
        transaccion: &mut PgConnection,
        empresa: EmpresaId,
        autor: &Autor,
        item: ItemPedidoId,
    ) -> impl Future<Output = Result<(), ErrorVentasApi>> + Send;
}
