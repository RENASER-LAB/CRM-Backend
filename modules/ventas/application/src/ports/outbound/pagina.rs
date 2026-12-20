//! Puertos de salida de la página de pago (spec 029). Se abre sin sesión: la empresa no la dice quien pide, sale del código del
//! enlace.

use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use std::future::Future;
use time::OffsetDateTime;
use ventas_api::{EnlacePagoId, PedidoId};
use ventas_domain::{CodigoDePago, DatosDeCobro, EstadoPedido, Monto};

/// Un enlace encontrado por su código, con las cifras de su pedido. Es una fila de lectura, no una entidad.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnlaceAbierto {
    pub empresa: EmpresaId,
    pub pedido: PedidoId,
    pub enlace: EnlacePagoId,
    /// La marca de lo que se compra; `None` si el pedido junta productos de varias.
    pub marca: Option<MarcaId>,
    /// El nombre de lo que se compra.
    pub concepto: String,
    pub monto: Monto,
    /// Σ de los pagos aprobados que citan este enlace, sin restar devoluciones: una devolución no vuelve a cobrar con él.
    pub pagado_por_enlace: Monto,
    pub vence_en: Option<OffsetDateTime>,
    pub estado_pedido: EstadoPedido,
    pub total: Monto,
    /// Lo pagado del pedido: aprobados menos devoluciones aprobadas.
    pub pagado: Monto,
    /// Si el pedido tiene una captura por revisar.
    pub por_revisar: bool,
}

/// Buscar el enlace de un código.
pub trait LeerEnlacePorCodigo: Send + Sync {
    /// El enlace de ese código en cualquier empresa, o `None`. Es lo único que se lee sin saber antes la empresa.
    fn por_codigo(
        &self,
        codigo: &CodigoDePago,
    ) -> impl Future<Output = Result<Option<EnlaceAbierto>, ErrorAlmacen>> + Send;
}

/// Leer con qué cobra una marca.
pub trait LeerDatosDeCobro: Send + Sync {
    /// Los datos de cobro de la marca o, si no tiene propios, los de toda la empresa. Sin ninguno, vacíos.
    fn datos_de_cobro(
        &self,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
    ) -> impl Future<Output = Result<DatosDeCobro, ErrorAlmacen>> + Send;
}

/// Leer el nombre público de una marca, que es del módulo de empresas.
pub trait LeerNombreDeMarca: Send + Sync {
    /// El nombre de la marca, o `None` si no es de la empresa.
    fn nombre_de_marca(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
    ) -> impl Future<Output = Result<Option<String>, ErrorAlmacen>> + Send;
}
