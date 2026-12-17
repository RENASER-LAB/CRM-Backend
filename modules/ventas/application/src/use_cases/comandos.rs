//! Los comandos de ventas: el servicio y su implementación de [`ComandosVentas`]. Cada método delega en el archivo de su tema
//! (`productos`, `pedidos`, `pagos`, `reembolsos`), que valida con el dominio y guarda por los puertos de escritura. Toda
//! escritura exige su permiso y que la empresa exista y esté activa; lo ajeno no existe.

use super::error::ErrorServicioVentas;
use crate::ports::inbound::{
    CambiosProducto, ComandosVentas, DatosEnlace, DatosPago, DatosPedido, DatosProducto, DatosReembolso,
    Revision,
};
use crate::ports::outbound::{AlmacenVentas, ConsultaEmpresa, Reloj, SeparacionDelPedido};
use crate::vista::{EnlaceVista, PagoVista, PedidoVista, ProductoVista, ReembolsoVista};
use kernel::{Actor, EmpresaId};
use ventas_api::{PagoId, PedidoId, ProductoId, ReembolsoId};

/// Los comandos, genéricos sobre el almacén de escritura, la consulta a empresas, el reloj y la separación del evento (DIP).
pub struct ServicioComandosVentas<A, E, R, S> {
    pub(super) almacen: A,
    pub(super) empresas: E,
    pub(super) reloj: R,
    pub(super) separacion: S,
}

impl<A, E, R, S> ServicioComandosVentas<A, E, R, S> {
    /// El almacén de escritura: las pruebas lo usan para mirar lo que quedó guardado.
    pub fn almacen(&self) -> &A {
        &self.almacen
    }

    /// Arma el servicio con sus puertos de salida; lo compone `apps/api` y lo llaman los handlers por [`ComandosVentas`].
    pub fn nuevo(almacen: A, empresas: E, reloj: R, separacion: S) -> Self {
        Self {
            almacen,
            empresas,
            reloj,
            separacion,
        }
    }
}

impl<A: AlmacenVentas, E: ConsultaEmpresa, R: Reloj, S: SeparacionDelPedido> ComandosVentas
    for ServicioComandosVentas<A, E, R, S>
{
    /// Ver `hacer_crear_producto`.
    async fn crear_producto(
        &self,
        a: &Actor,
        e: EmpresaId,
        d: DatosProducto,
    ) -> Result<ProductoVista, ErrorServicioVentas> {
        self.hacer_crear_producto(a, e, d).await
    }

    /// Ver `hacer_editar_producto`.
    async fn editar_producto(
        &self,
        a: &Actor,
        e: EmpresaId,
        p: ProductoId,
        c: CambiosProducto,
    ) -> Result<ProductoVista, ErrorServicioVentas> {
        self.hacer_editar_producto(a, e, p, c).await
    }

    /// Ver `hacer_cambiar_estado`.
    async fn cambiar_estado_producto(
        &self,
        a: &Actor,
        e: EmpresaId,
        p: ProductoId,
        estado: &str,
    ) -> Result<ProductoVista, ErrorServicioVentas> {
        self.hacer_cambiar_estado(a, e, p, estado).await
    }

    /// Ver `hacer_crear_pedido`.
    async fn crear_pedido(
        &self,
        a: &Actor,
        e: EmpresaId,
        d: DatosPedido,
    ) -> Result<PedidoVista, ErrorServicioVentas> {
        self.hacer_crear_pedido(a, e, d).await
    }

    /// Ver `hacer_anular_pedido`.
    async fn anular_pedido(&self, a: &Actor, e: EmpresaId, p: PedidoId) -> Result<(), ErrorServicioVentas> {
        self.hacer_anular_pedido(a, e, p).await
    }

    /// Ver `hacer_registrar_enlace`.
    async fn registrar_enlace(
        &self,
        a: &Actor,
        e: EmpresaId,
        p: PedidoId,
        d: DatosEnlace,
    ) -> Result<EnlaceVista, ErrorServicioVentas> {
        self.hacer_registrar_enlace(a, e, p, d).await
    }

    /// Ver `hacer_registrar_pago`.
    async fn registrar_pago(
        &self,
        a: &Actor,
        e: EmpresaId,
        p: PedidoId,
        d: DatosPago,
    ) -> Result<PagoVista, ErrorServicioVentas> {
        self.hacer_registrar_pago(a, e, p, d).await
    }

    /// Ver `hacer_revisar_pago`.
    async fn revisar_pago(
        &self,
        a: &Actor,
        e: EmpresaId,
        p: PagoId,
        r: Revision,
    ) -> Result<PagoVista, ErrorServicioVentas> {
        self.hacer_revisar_pago(a, e, p, r).await
    }

    /// Ver `hacer_registrar_reembolso`.
    async fn registrar_reembolso(
        &self,
        a: &Actor,
        e: EmpresaId,
        p: PagoId,
        d: DatosReembolso,
    ) -> Result<ReembolsoVista, ErrorServicioVentas> {
        self.hacer_registrar_reembolso(a, e, p, d).await
    }

    /// Ver `hacer_aprobar_reembolso`.
    async fn aprobar_reembolso(
        &self,
        a: &Actor,
        e: EmpresaId,
        r: ReembolsoId,
    ) -> Result<ReembolsoVista, ErrorServicioVentas> {
        self.hacer_aprobar_reembolso(a, e, r).await
    }
}
