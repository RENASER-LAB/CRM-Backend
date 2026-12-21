//! Puertos de salida de la página de pago (spec 029). Se abre sin sesión: la empresa no la dice quien pide, sale del código del
//! enlace.

use super::ErrorGuardar;
use kernel::{Autor, EmpresaId, ErrorAlmacen, MarcaId, UsuarioId};
use std::future::Future;
use time::OffsetDateTime;
use ventas_api::{EnlacePagoId, ItemPedidoId, PedidoId};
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

/// Crear el código de una página nueva y saber en qué dirección se abre.
pub trait NuevaPaginaDePago: Send + Sync {
    /// Un código al azar que no se puede adivinar; cada llamada da uno distinto.
    fn codigo(&self) -> Result<CodigoDePago, ErrorAlmacen>;
    /// La dirección pública de la página de ese código.
    fn direccion(&self, codigo: &CodigoDePago) -> String;
}

/// Hasta cuándo se puede pagar un pedido. El límite es de la inscripción, que es de eventos.
pub trait LimiteDelPedido: Send + Sync {
    /// El límite de pago de la inscripción de esos ítems; `None` si no son de un evento o no tiene límite.
    fn limite_de_pago(
        &self,
        empresa: EmpresaId,
        items: &[ItemPedidoId],
    ) -> impl Future<Output = Result<Option<OffsetDateTime>, ErrorAlmacen>> + Send;
}

/// Los datos de cobro guardados para una marca (o para toda la empresa) y su versión, que cambia con cada edición.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CobroPropio {
    pub datos: DatosDeCobro,
    pub version: String,
}

/// Un cambio de los datos de cobro.
#[derive(Debug, Clone, Copy)]
pub struct CambioDeCobro<'a> {
    /// `None` = los de toda la empresa.
    pub marca: Option<MarcaId>,
    /// La persona del equipo que los cambia.
    pub quien: UsuarioId,
    pub datos: &'a DatosDeCobro,
    /// La versión que esa persona vio; `None` si no había nada guardado.
    pub version: Option<&'a str>,
}

/// Ver y cambiar con qué cobra una marca.
pub trait AlmacenDeCobros: Send + Sync {
    /// Lo guardado justo para esa marca (o para la empresa, sin marca), sin mirar lo que heredaría.
    fn propio(
        &self,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
    ) -> impl Future<Output = Result<Option<CobroPropio>, ErrorAlmacen>> + Send;
    /// Guarda el cambio con su auditoría (el antes y el después) en una transacción y devuelve la versión nueva. `CambioAjeno` si lo
    /// guardado ya no es la versión que se vio.
    fn guardar_cobro(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        cambio: CambioDeCobro<'_>,
    ) -> impl Future<Output = Result<String, ErrorGuardar>> + Send;
}
