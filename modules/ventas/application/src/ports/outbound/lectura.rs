//! Puertos de salida de las consultas: leen cifras y vistas por SQL directo, sin cargar entidades del dominio ni escribir.

use kernel::{EmpresaId, ErrorAlmacen};
use std::future::Future;
use ventas_api::{ItemPedidoId, PedidoId, ProductoId};
use ventas_domain::Monto;

/// Lo que la base suma de un pedido para calcular su cobro: el total de sus ítems, lo pagado (aprobados menos devoluciones
/// aprobadas) y si ya se mandó un enlace de pago.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CifrasDeCobro {
    pub item: ItemPedidoId,
    pub pedido: PedidoId,
    pub total: Monto,
    pub pagado: Monto,
    pub enlace_enviado: bool,
}

/// Leer el cobro de varios ítems en una sola consulta (sin N+1).
pub trait LeerCobros: Send + Sync {
    /// Las cifras del pedido de cada ítem pedido; los que no existen en la empresa no aparecen.
    fn cifras_de_items(
        &self,
        empresa: EmpresaId,
        items: &[ItemPedidoId],
    ) -> impl Future<Output = Result<Vec<CifrasDeCobro>, ErrorAlmacen>> + Send;
}

/// Leer productos para otros módulos.
pub trait LeerProductos: Send + Sync {
    /// ¿Existe el producto en la empresa?
    fn existe(
        &self,
        empresa: EmpresaId,
        producto: ProductoId,
    ) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
}
