//! Puertos de salida de los dos lados hacia ventas, como lectura. Eventos no lee las tablas de ventas (ARCH-04): pregunta por
//! su API pública. Crear el producto o el pedido NO está aquí: va dentro de un solo método de escritura (`crear_evento` e
//! `inscribir`) para que sea todo o nada en la misma transacción.

use eventos_api::{PedidoItemId, ProductoId};
use kernel::{ContactoId, EmpresaId, ErrorAlmacen, MarcaId, MarcasVisibles};
use std::future::Future;
use time::OffsetDateTime;

/// La moneda de un producto: la base admite `PEN` o `USD`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moneda {
    Pen,
    Usd,
}

/// Un producto de ventas que es un evento, tal como lo muestra eventos. Su marca decide quién lo ve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductoLeido {
    pub id: ProductoId,
    pub marca: MarcaId,
    pub nombre: String,
    pub precio_centavos: i64,
    pub moneda: Moneda,
    /// `borrador`, `a_la_venta` o `cerrado`.
    pub estado: String,
}

/// Lo que ventas calcula de un ítem de pedido (nada de esto se guarda en eventos).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CobroLeido {
    pub item: PedidoItemId,
    pub total_centavos: i64,
    pub pagado_centavos: i64,
    pub saldo_centavos: i64,
    /// `pagado`, `parcial`, `vencido` o `pendiente`.
    pub estado: String,
    /// `por-enviar`, `enlace`, `parcial`, `vencido` o `cobrado`.
    pub etapa: String,
}

/// Leer productos de ventas (por su API pública).
pub trait LeerProductos: Send + Sync {
    /// Productos por id, en un solo viaje. Los que no existen no vienen.
    fn de_ids(
        &self,
        empresa: EmpresaId,
        ids: &[ProductoId],
    ) -> impl Future<Output = Result<Vec<ProductoLeido>, ErrorAlmacen>> + Send;

    /// Los productos de tipo evento de las marcas que ve la persona (todas o solo esas). Con eso se filtran las consultas de
    /// eventos por marca.
    fn de_eventos_visibles(
        &self,
        empresa: EmpresaId,
        marcas: &MarcasVisibles,
    ) -> impl Future<Output = Result<Vec<ProductoLeido>, ErrorAlmacen>> + Send;
}

/// De qué ítem se pide el cobro y con qué reglas de eventos: la separación (`eventos.porcentaje_separacion`) y el límite de pago
/// (`inscripciones.limite_pago`) viven aquí, así que los trae quien pregunta (ventas no los conoce).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreguntaDeCobro {
    pub item: PedidoItemId,
    pub porcentaje_separacion: u8,
    pub limite_pago: Option<OffsetDateTime>,
}

/// Leer lo cobrado de las inscripciones.
pub trait LeerCobros: Send + Sync {
    /// El cobro de varios ítems en un solo viaje (sin N+1), a la hora `ahora`. Un ítem sin pagos viene con pagado 0.
    fn de_items(
        &self,
        empresa: EmpresaId,
        preguntas: &[PreguntaDeCobro],
        ahora: OffsetDateTime,
    ) -> impl Future<Output = Result<Vec<CobroLeido>, ErrorAlmacen>> + Send;
}

/// Una pregunta de «compró después»: ¿este contacto, que asistió a un evento, tiene una compra pagada de OTRO producto posterior
/// a su llegada?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompraPosterior {
    pub evento: ProductoId,
    pub contacto: ContactoId,
    pub despues_de: OffsetDateTime,
}

/// Leer compras posteriores (por la API pública de ventas), para la columna «compraron» del embudo.
pub trait LeerCompras: Send + Sync {
    /// De esas preguntas, las que se cumplen: el contacto tiene un pedido con un pago aprobado, de un producto distinto del
    /// evento, registrado después de `despues_de`. Un solo viaje para todas.
    fn compraron_despues(
        &self,
        empresa: EmpresaId,
        preguntas: &[CompraPosterior],
    ) -> impl Future<Output = Result<Vec<CompraPosterior>, ErrorAlmacen>> + Send;
}
