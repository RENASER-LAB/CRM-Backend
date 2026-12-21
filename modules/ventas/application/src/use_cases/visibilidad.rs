//! Ocultar lo de una marca que quien pide no ve (ABAC, spec 019): un producto, un pedido, un pago o un reembolso de una marca que
//! no se ve «no existe» (404), igual que lo de otra empresa. Lo usan los comandos justo después de comprobar el permiso.

use super::acceso::{marcas_del_actor, se_ven};
use super::comandos::ServicioComandosVentas;
use super::error::ErrorServicioVentas;
use crate::ports::outbound::{
    AlmacenDeCapturas, AlmacenVentas, LeerMarcasVisibles, Objetivo, ResolverPedido,
};
use kernel::{Actor, EmpresaId, MarcaId};
use ventas_api::ProductoId;

impl<A, E, R, S, V, K> ServicioComandosVentas<A, E, R, S, V, K>
where
    A: AlmacenVentas,
    V: LeerMarcasVisibles,
    K: AlmacenDeCapturas,
{
    /// La marca tiene que verse; si no, «no existe». La usa crear producto.
    pub(super) async fn exigir_marca(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        marca: MarcaId,
    ) -> Result<(), ErrorServicioVentas> {
        let visibles = marcas_del_actor(&self.marcas, actor, empresa).await?;
        visibles
            .permite(marca)
            .then_some(())
            .ok_or(ErrorServicioVentas::NoExiste("la marca"))
    }

    /// El producto tiene que existir en la empresa y ser de una marca que se ve; si no, «no existe». La usan editar y cambiar estado.
    pub(super) async fn exigir_producto(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
    ) -> Result<(), ErrorServicioVentas> {
        let cargados = self.almacen.cargar(empresa, &[producto]).await?;
        let marca = cargados
            .first()
            .map(|p| p.producto.marca())
            .ok_or(ErrorServicioVentas::NoExiste("el producto"))?;
        let visibles = marcas_del_actor(&self.marcas, actor, empresa).await?;
        visibles
            .permite(marca)
            .then_some(())
            .ok_or(ErrorServicioVentas::NoExiste("el producto"))
    }

    /// El pedido (o el del pago o reembolso) tiene que existir en la empresa y todos sus productos ser de marcas que se ven; si no,
    /// «no existe» con el nombre `que`. La usan los comandos de pedidos, pagos y reembolsos.
    pub(super) async fn exigir_objetivo(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        objetivo: Objetivo,
        que: &'static str,
    ) -> Result<(), ErrorServicioVentas> {
        objetivo_visible(&self.almacen, &self.marcas, actor, empresa, objetivo, que).await
    }
}

/// Lo mismo que [`ServicioComandosVentas::exigir_objetivo`], con los puertos sueltos: la usa también el enlace a la página de pago.
pub(super) async fn objetivo_visible(
    almacen: &impl ResolverPedido,
    marcas: &impl LeerMarcasVisibles,
    actor: &Actor,
    empresa: EmpresaId,
    objetivo: Objetivo,
    que: &'static str,
) -> Result<(), ErrorServicioVentas> {
    let del_pedido = almacen
        .marcas_de(empresa, objetivo)
        .await?
        .ok_or(ErrorServicioVentas::NoExiste(que))?;
    let visibles = marcas_del_actor(marcas, actor, empresa).await?;
    se_ven(&visibles, &del_pedido)
        .then_some(())
        .ok_or(ErrorServicioVentas::NoExiste(que))
}
