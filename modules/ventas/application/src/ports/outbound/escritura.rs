//! Puertos de salida de los comandos. Cada método recibe el [`Autor`] y deja su fila de auditoría en la MISMA transacción: si
//! el cambio falla no queda fila, y si la fila falla no se guarda el cambio. Lo que decide cada cambio (las reglas) lo pone el
//! caso de uso en un cierre puro que el adaptador corre DENTRO de la transacción, con el pedido ya bloqueado (`FOR UPDATE`):
//! así dos operaciones a la vez sobre el mismo pedido se turnan.

use kernel::{Autor, ContactoId, EmpresaId, ErrorAlmacen, MarcaId, OportunidadId, UsuarioId};
use std::future::Future;
use time::OffsetDateTime;
use uuid::Uuid;
use ventas_api::{EnlacePagoId, ItemPedidoId, PagoId, PedidoId, ProductoId, ReembolsoId};
use ventas_domain::{CodigoDePago, EnlacePago, ErrorVentas, Pago, Pedido, Producto, Reembolso};

/// Por qué no se pudo guardar.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorGuardar {
    /// El pedido, el pago, el reembolso o el producto no existe en la empresa.
    #[error("{0} no existe")]
    NoExiste(&'static str),
    /// Una regla del dominio dijo que no, dentro de la transacción (por ejemplo, un reembolso que pasa del pago).
    #[error(transparent)]
    Dominio(#[from] ErrorVentas),
    /// La misma operación externa (`via` + `id_externo`) ya estaba registrada.
    #[error("esa operación ya se registró")]
    OperacionRepetida,
    /// Otra persona lo cambió desde que se leyó: hay que volver a mirarlo antes de guardar.
    #[error("{0} cambió mientras tanto")]
    CambioAjeno(&'static str),
    /// Alguien de ese pedido ya ingresó a su evento: el pedido no se anula hasta deshacer su llegada. Lo dice el enganche.
    #[error("alguien de ese pedido ya ingresó")]
    YaIngreso,
    /// Una persona, marca, contacto, oportunidad, archivo o producto que no es de la empresa (lo dice la clave foránea).
    #[error("{0} no es de la empresa")]
    ReferenciaInvalida(&'static str),
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Un producto con su id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductoCargado {
    pub id: ProductoId,
    pub producto: Producto,
}

/// Guardar productos y cambiarlos bajo bloqueo.
pub trait GuardarProducto: Send + Sync {
    /// Guarda un producto nuevo (con el estado que trae) y anota «crear».
    fn crear(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        producto: &Producto,
    ) -> impl Future<Output = Result<ProductoId, ErrorGuardar>> + Send;
    /// Bloquea el producto, le aplica `cambiar` y guarda lo que cambió con su auditoría. `NoExiste` si no es de la empresa.
    fn actualizar<F>(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        producto: ProductoId,
        cambiar: F,
    ) -> impl Future<Output = Result<Producto, ErrorGuardar>> + Send
    where
        F: FnOnce(&mut Producto) -> Result<(), ErrorVentas> + Send;
}

/// Cargar productos para armar un pedido (lado de escritura: el caso de uso decide con ellos).
pub trait CargarProductos: Send + Sync {
    /// Los productos pedidos que existen en la empresa; los demás no aparecen.
    fn cargar(
        &self,
        empresa: EmpresaId,
        ids: &[ProductoId],
    ) -> impl Future<Output = Result<Vec<ProductoCargado>, ErrorAlmacen>> + Send;
}

/// Un pedido por guardar con sus referencias.
#[derive(Debug, Clone)]
pub struct PedidoPorGuardar<'a> {
    pub pedido: &'a Pedido,
    pub contacto: ContactoId,
    pub oportunidad: Option<OportunidadId>,
    pub creado_por: Option<UsuarioId>,
}

/// El pedido guardado: su id y los de sus ítems en el orden en que estaban.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PedidoGuardado {
    pub id: PedidoId,
    pub items: Vec<ItemPedidoId>,
}

/// Crear un pedido con sus ítems.
pub trait CrearPedido: Send + Sync {
    /// Guarda el pedido y sus ítems en una transacción, con su auditoría.
    fn crear_pedido(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        nuevo: PedidoPorGuardar<'_>,
    ) -> impl Future<Output = Result<PedidoGuardado, ErrorGuardar>> + Send;
}

/// Un reembolso con su id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReembolsoCargado {
    pub id: ReembolsoId,
    pub reembolso: Reembolso,
}

/// Un pedido tal como está guardado, con todo lo que las reglas de cobro necesitan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PedidoCargado {
    pub id: PedidoId,
    pub pedido: Pedido,
    pub pagos: Vec<Pago>,
    pub reembolsos: Vec<ReembolsoCargado>,
}

/// Qué pedido se bloquea: el mismo, el de un pago o el de un reembolso.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Objetivo {
    Pedido(PedidoId),
    Pago(PagoId),
    Reembolso(ReembolsoId),
}

/// Lo que decide un cambio sobre un pedido. El adaptador lo escribe y lo audita. Los ids nuevos los trae el cierre (los pide al
/// adaptador como su segundo parámetro, ya generados por la base).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cambio {
    /// El pedido pasa a anulado.
    Anulado,
    /// Un enlace de pago: el de una pasarela, anotado a mano, o el de la página de pago, con su `codigo` (spec 029).
    EnlaceRegistrado {
        id: EnlacePagoId,
        enlace: EnlacePago,
        codigo: Option<CodigoDePago>,
        enviado_en: Option<OffsetDateTime>,
        vence_en: Option<OffsetDateTime>,
    },
    /// Un pago recibido (por pasarela nace aprobado; por captura, por revisar).
    PagoRegistrado {
        pago: Pago,
        enlace: Option<EnlacePagoId>,
        id_externo: Option<String>,
        comprobante: Option<Uuid>,
    },
    /// Un pago revisado; si `confirma_pedido`, el pedido también pasa a confirmado.
    PagoRevisado { pago: Pago, confirma_pedido: bool },
    /// Un reembolso registrado.
    ReembolsoRegistrado { id: ReembolsoId, reembolso: Reembolso },
    /// Un reembolso aprobado.
    ReembolsoAprobado { id: ReembolsoId, reembolso: Reembolso },
    /// Un reembolso rechazado (con quién, cuándo y por qué en el propio reembolso).
    ReembolsoRechazado { id: ReembolsoId, reembolso: Reembolso },
}

/// Cambiar un pedido bajo bloqueo. Es el corazón de la concurrencia: revisar pagos, reembolsar y anular se turnan.
pub trait ActualizarPedido: Send + Sync {
    /// En UNA transacción corta: bloquea el pedido del `objetivo` (`FOR UPDATE`), lo carga con sus pagos y reembolsos, corre
    /// `decidir(&pedido, id_nuevo)`, escribe el [`Cambio`] resultante con su auditoría, avisa al enganche de infraestructura y
    /// confirma. Si cualquiera falla, no queda nada. `NoExiste` si el objetivo no es de la empresa.
    fn sobre_pedido<F>(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        objetivo: Objetivo,
        decidir: F,
    ) -> impl Future<Output = Result<Cambio, ErrorGuardar>> + Send
    where
        F: FnOnce(&PedidoCargado, Uuid) -> Result<Cambio, ErrorVentas> + Send;
}

/// Buscar a qué pedido pertenece un pago, y de qué marcas son los productos de un pedido, pago o reembolso (para ocultar lo
/// que la persona no ve) antes de decidir un cambio.
pub trait ResolverPedido: Send + Sync {
    /// Los ítems del pedido, en el orden en que se crearon (eventos solo conoce ítems, para preguntar por la separación).
    fn items_de(
        &self,
        empresa: EmpresaId,
        pedido: PedidoId,
    ) -> impl Future<Output = Result<Vec<ItemPedidoId>, ErrorAlmacen>> + Send;
    /// Las marcas de los productos del pedido del objetivo, o `None` si el objetivo no es de la empresa.
    fn marcas_de(
        &self,
        empresa: EmpresaId,
        objetivo: Objetivo,
    ) -> impl Future<Output = Result<Option<Vec<MarcaId>>, ErrorAlmacen>> + Send;
    /// El pedido del pago, o `None` si el pago no es de la empresa.
    fn de_pago(
        &self,
        empresa: EmpresaId,
        pago: PagoId,
    ) -> impl Future<Output = Result<Option<PedidoId>, ErrorAlmacen>> + Send;
}

/// Todo lo que necesitan los comandos del lado de escritura, junto. Se arma solo para cualquier tipo que implemente los cinco
/// puertos: así los servicios piden un solo parámetro en vez de cinco.
pub trait AlmacenVentas:
    GuardarProducto + CargarProductos + CrearPedido + ActualizarPedido + ResolverPedido
{
}

impl<T> AlmacenVentas for T where
    T: GuardarProducto + CargarProductos + CrearPedido + ActualizarPedido + ResolverPedido
{
}
