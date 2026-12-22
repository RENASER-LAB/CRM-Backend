//! El enganche de infraestructura que deja a otro módulo reaccionar dentro de la transacción de un cambio de pedido.
//!
//! «Pago aprobado confirma la inscripción» tiene que ocurrir en la MISMA transacción que aprueba el pago. Pero eventos depende
//! de ventas (y no al revés: sería un ciclo). Por eso ventas define este trait, que recibe la transacción abierta, y `apps/api`
//! pone la implementación real con `eventos-outbound` (T5). El tipo de SQLx no sale de este crate: lo implementan solo
//! adaptadores de salida.

use kernel::{Autor, EmpresaId};
use sqlx::PgConnection;
use std::future::Future;
use ventas_api::{ItemPedidoId, PagoId, PedidoId, ProductoId};
use ventas_application::ports::outbound::ErrorGuardar;

/// Qué pasó con el pedido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoDeCambio {
    /// Un pago quedó aprobado (por pasarela al llegar, o por una persona al validar la captura).
    PagoAprobado,
    /// Una persona rechazó un pago.
    PagoRechazado,
    /// El pedido pasó de abierto a confirmado (llegó a la separación).
    PedidoConfirmado,
    /// El pedido quedó anulado.
    PedidoAnulado,
    /// Se aprobó una devolución.
    ReembolsoAprobado,
}

/// Un ítem del pedido que cambió: su id (el que guarda la inscripción) y su producto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemDelPedido {
    pub item: ItemPedidoId,
    pub producto: ProductoId,
}

/// Lo que se le cuenta al enganche.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CambioDePedido {
    pub empresa: EmpresaId,
    pub pedido: PedidoId,
    pub items: Vec<ItemDelPedido>,
    pub tipo: TipoDeCambio,
    /// Quién originó el cambio (la persona que aprobó el pago, por ejemplo): lo que el enganche escriba a su vez queda a su nombre.
    pub autor: Autor,
    /// El pago involucrado, si el cambio es de un pago.
    pub pago: Option<PagoId>,
}

/// Se llama dentro de la transacción de un cambio de pedido, ANTES de confirmarla y con la empresa ya fijada. Si devuelve error,
/// se deshace todo el cambio. Debe ser corto: nada de esperar a un servicio externo con la transacción abierta (ARCH-06).
pub trait AlCambiarPedido: Send + Sync {
    /// Reacciona al cambio usando la misma conexión de la transacción.
    fn al_cambiar(
        &self,
        transaccion: &mut PgConnection,
        cambio: &CambioDePedido,
    ) -> impl Future<Output = Result<(), ErrorGuardar>> + Send;
}

/// El enganche por defecto: no hace nada.
#[derive(Debug, Clone, Copy, Default)]
pub struct SinEnganche;

impl AlCambiarPedido for SinEnganche {
    /// No hace nada y deja confirmar.
    async fn al_cambiar(&self, _: &mut PgConnection, _: &CambioDePedido) -> Result<(), ErrorGuardar> {
        Ok(())
    }
}
