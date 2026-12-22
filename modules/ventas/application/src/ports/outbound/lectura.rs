//! Puertos de salida de las consultas: leen cifras y vistas por SQL directo, sin cargar entidades del dominio ni escribir.

use kernel::{EmpresaId, ErrorAlmacen, Limite, MarcaId, UsuarioId};
use std::future::Future;
use time::OffsetDateTime;
use uuid::Uuid;
use ventas_api::{CompraPosterior, ItemPedidoId, PagoId, PedidoId, ProductoId, ReembolsoPorAprobar};
use ventas_domain::{EstadoPago, EstadoProducto, Monto, TipoProducto, Via};

/// Un pago del pedido tal como lo lee la base, con lo que ya se pidió devolver de él. No es la entidad del dominio: es una
/// fila de lectura.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PagoDeCifras {
    pub id: Uuid,
    pub via: Via,
    pub monto: Monto,
    pub estado: EstadoPago,
    pub recibido_en: OffsetDateTime,
    pub comprobante: Option<Uuid>,
    /// Σ de sus reembolsos, aprobados o no.
    pub reembolsado: Monto,
}

/// Lo que la base suma de un pedido para calcular su cobro: el total de sus ítems, lo pagado (aprobados menos devoluciones
/// aprobadas), cuántos enlaces hay y si alguno ya se envió, y sus pagos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CifrasDeCobro {
    pub item: ItemPedidoId,
    pub pedido: PedidoId,
    pub total: Monto,
    pub pagado: Monto,
    pub enlace_enviado: bool,
    pub enlaces: u32,
    pub pagos: Vec<PagoDeCifras>,
    /// Si el pedido está anulado: lo cobrado es para devolver, no para cobrar.
    pub anulado: bool,
}

/// Leer el cobro de varios ítems en una sola consulta (sin N+1).
pub trait LeerCobros: Send + Sync {
    /// Las cifras del pedido de cada ítem pedido, con sus pagos; los que no existen en la empresa no aparecen.
    fn cifras_de_items(
        &self,
        empresa: EmpresaId,
        items: &[ItemPedidoId],
    ) -> impl Future<Output = Result<Vec<CifrasDeCobro>, ErrorAlmacen>> + Send;
}

/// Un producto tal como lo lee la base. No es la entidad del dominio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductoDeLista {
    pub id: ProductoId,
    pub marca: MarcaId,
    pub responsable: Option<UsuarioId>,
    pub nombre: String,
    pub tipo: TipoProducto,
    pub precio: Monto,
    pub estado: EstadoProducto,
}

/// Una pregunta de «compró después» (ver `ventas_api::CompraPosterior`).
pub type PreguntaDeCompra = CompraPosterior;

/// Leer productos para otros módulos.
pub trait LeerProductos: Send + Sync {
    /// Productos por id, en un solo viaje; los que no existen en la empresa no vienen.
    fn de_ids(
        &self,
        empresa: EmpresaId,
        ids: &[ProductoId],
    ) -> impl Future<Output = Result<Vec<ProductoDeLista>, ErrorAlmacen>> + Send;
    /// Productos de una clase de las marcas dadas (`None` = todas), del más nuevo al más viejo.
    fn por_marcas(
        &self,
        empresa: EmpresaId,
        tipo: TipoProducto,
        marcas: Option<&[MarcaId]>,
    ) -> impl Future<Output = Result<Vec<ProductoDeLista>, ErrorAlmacen>> + Send;
    /// ¿Existe el producto en la empresa?
    fn existe(
        &self,
        empresa: EmpresaId,
        producto: ProductoId,
    ) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
}

/// Leer compras de un contacto.
pub trait LeerCompras: Send + Sync {
    /// De esas preguntas, las que se cumplen: el contacto tiene un pedido con un pago aprobado, de un producto distinto del
    /// evento, registrado después de `despues_de`. Un solo viaje para todas.
    fn compraron_despues(
        &self,
        empresa: EmpresaId,
        preguntas: &[PreguntaDeCompra],
    ) -> impl Future<Output = Result<Vec<PreguntaDeCompra>, ErrorAlmacen>> + Send;
}

/// Leer las devoluciones que esperan una decisión.
pub trait LeerReembolsos: Send + Sync {
    /// Las que nadie aprobó ni rechazó, de pedidos cuyos productos son todos de esas marcas (`None` = todas), primero la que más
    /// espera y hasta `limite`. Un solo viaje.
    fn por_aprobar(
        &self,
        empresa: EmpresaId,
        marcas: Option<&[MarcaId]>,
        limite: Limite,
    ) -> impl Future<Output = Result<Vec<ReembolsoPorAprobar>, ErrorAlmacen>> + Send;
}

/// El archivo de la captura de un pago y las marcas de los productos de su pedido (para decidir si quien pregunta lo ve).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComprobanteDePago {
    pub comprobante: Option<Uuid>,
    pub marcas: Vec<MarcaId>,
}

/// Leer a qué captura corresponde un pago.
pub trait LeerComprobantes: Send + Sync {
    /// El comprobante del pago y las marcas de su pedido, o `None` si el pago no es de la empresa.
    fn del_pago(
        &self,
        empresa: EmpresaId,
        pago: PagoId,
    ) -> impl Future<Output = Result<Option<ComprobanteDePago>, ErrorAlmacen>> + Send;
}
