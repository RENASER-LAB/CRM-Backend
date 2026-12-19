//! Puerto de entrada de los comandos de ventas. Datos simples; el caso de uso los valida con el dominio (ARCH-03).

use crate::use_cases::ErrorServicioVentas;
use crate::vista::{EnlaceVista, PagoVista, PedidoVista, ProductoVista, ReembolsoVista};
use kernel::{Actor, ContactoId, EmpresaId, MarcaId, OportunidadId, UsuarioId};
use std::future::Future;
use time::OffsetDateTime;
use uuid::Uuid;
use ventas_api::{EnlacePagoId, ItemNuevo, PagoId, PedidoId, ProductoId, ReembolsoId};

/// Crear un producto (siempre nace en borrador).
#[derive(Debug, Clone)]
pub struct DatosProducto {
    pub marca_id: MarcaId,
    pub responsable_id: Option<UsuarioId>,
    pub nombre: String,
    pub tipo: String,
    pub precio_centimos: i64,
    pub moneda: String,
}

/// Cambiar un producto: solo lo que viene. `responsable_id`: `Some(None)` lo deja sin responsable.
#[derive(Debug, Clone, Default)]
pub struct CambiosProducto {
    pub nombre: Option<String>,
    pub precio_centimos: Option<i64>,
    pub responsable_id: Option<Option<UsuarioId>>,
}

/// Crear el pedido de una persona.
#[derive(Debug, Clone)]
pub struct DatosPedido {
    pub contacto_id: ContactoId,
    pub oportunidad_id: Option<OportunidadId>,
    pub moneda: String,
    pub items: Vec<ItemNuevo>,
}

/// De cuánto es un enlace de pago: el total del pedido, lo que falta o un monto a mano (la diferencia, por ejemplo).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MontoDelEnlace {
    Total,
    Saldo,
    Otro(i64),
}

/// Registrar a mano un enlace de pago que se creó fuera.
#[derive(Debug, Clone)]
pub struct DatosEnlace {
    pub monto: MontoDelEnlace,
    pub url: String,
    /// Si ya se le mandó a la persona: guarda la hora de ahora en `enviado_en`.
    pub enviado: bool,
    pub vence_en: Option<OffsetDateTime>,
}

/// Registrar un pago con captura (yape o transferencia); nace por revisar.
#[derive(Debug, Clone)]
pub struct DatosPago {
    pub via: String,
    pub monto_centimos: i64,
    /// El número de operación; con la misma vía no se registra dos veces.
    pub id_externo: Option<String>,
    /// El archivo de la captura, ya subido a archivos.
    pub comprobante_id: Option<Uuid>,
    pub enlace_pago_id: Option<EnlacePagoId>,
}

/// Registrar un pago con la imagen de su captura (la sube una persona): el tipo se saca de los bytes y tiene que coincidir con el
/// `Content-Type` declarado.
#[derive(Debug, Clone)]
pub struct DatosPagoConCaptura {
    pub via: String,
    pub monto_centimos: i64,
    pub id_externo: Option<String>,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// Qué se decide de un pago por revisar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Revision {
    Aprobar,
    Rechazar,
}

/// Pedir la devolución de un pago aprobado.
#[derive(Debug, Clone)]
pub struct DatosReembolso {
    pub monto_centimos: i64,
    pub motivo: String,
}

/// Todo lo que cambia ventas en nombre de una persona del equipo, cuyo permiso decide el caso de uso (ARCH-02). Lo implementa
/// [`crate::ServicioComandosVentas`] y lo llaman los `POST` y `PATCH` del adaptador HTTP.
pub trait ComandosVentas: Send + Sync {
    /// Crea un producto en borrador (`productos:manejar`).
    fn crear_producto(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: DatosProducto,
    ) -> impl Future<Output = Result<ProductoVista, ErrorServicioVentas>> + Send;
    /// Cambia nombre, precio o responsable (`productos:manejar`).
    fn editar_producto(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        cambios: CambiosProducto,
    ) -> impl Future<Output = Result<ProductoVista, ErrorServicioVentas>> + Send;
    /// Avanza el estado: borrador → a_la_venta → cerrado (`productos:manejar`).
    fn cambiar_estado_producto(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        estado: &str,
    ) -> impl Future<Output = Result<ProductoVista, ErrorServicioVentas>> + Send;
    /// Crea un pedido con sus ítems (`inscripciones:manejar`).
    fn crear_pedido(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: DatosPedido,
    ) -> impl Future<Output = Result<PedidoVista, ErrorServicioVentas>> + Send;
    /// Anula un pedido abierto o confirmado (`inscripciones:manejar`).
    fn anular_pedido(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        pedido: PedidoId,
    ) -> impl Future<Output = Result<(), ErrorServicioVentas>> + Send;
    /// Anota un enlace de pago hecho a mano (`inscripciones:manejar`).
    fn registrar_enlace(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        pedido: PedidoId,
        datos: DatosEnlace,
    ) -> impl Future<Output = Result<EnlaceVista, ErrorServicioVentas>> + Send;
    /// Registra un pago con captura, por revisar (`pagos:validar`).
    fn registrar_pago(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        pedido: PedidoId,
        datos: DatosPago,
    ) -> impl Future<Output = Result<PagoVista, ErrorServicioVentas>> + Send;
    /// Registra un pago por revisar con su captura (`pagos:validar`): comprueba permiso, marcas y pedido ANTES de guardar los
    /// bytes, y si el pago no se guarda no deja la captura suelta.
    fn registrar_pago_con_captura(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        pedido: PedidoId,
        datos: DatosPagoConCaptura,
    ) -> impl Future<Output = Result<PagoVista, ErrorServicioVentas>> + Send;
    /// Valida o rechaza un pago por revisar; al llegar a la separación, el pedido queda confirmado (`pagos:validar`).
    fn revisar_pago(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        pago: PagoId,
        revision: Revision,
    ) -> impl Future<Output = Result<PagoVista, ErrorServicioVentas>> + Send;
    /// Pide la devolución de un pago aprobado (`reembolsos:registrar`).
    fn registrar_reembolso(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        pago: PagoId,
        datos: DatosReembolso,
    ) -> impl Future<Output = Result<ReembolsoVista, ErrorServicioVentas>> + Send;
    /// Aprueba una devolución; nunca la aprueba quien la pidió (`reembolsos:aprobar`).
    fn aprobar_reembolso(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        reembolso: ReembolsoId,
    ) -> impl Future<Output = Result<ReembolsoVista, ErrorServicioVentas>> + Send;
    /// Rechaza una devolución pendiente, con su motivo; nunca la rechaza quien la pidió (`reembolsos:aprobar`). Su monto queda
    /// libre (aclarado 24).
    fn rechazar_reembolso(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        reembolso: ReembolsoId,
        motivo: String,
    ) -> impl Future<Output = Result<ReembolsoVista, ErrorServicioVentas>> + Send;
}
