//! Lo único de ventas que otros módulos (eventos) pueden usar: los datos del producto de un evento y del pedido de una
//! inscripción (que ventas crea con funciones de infraestructura dentro de la transacción de eventos), saber si un producto
//! existe y leer el cobro de varios ítems de una sola vez. Ninguna operación recibe un actor: quien
//! llama ya decidió el permiso (igual que `seguimiento-api`). No lleva tipos de infraestructura ni de dominio: los montos van en
//! céntimos (`numeric(12,2)` × 100) y la moneda como su código («PEN» o «USD»).

use kernel::{ContactoId, EmpresaId, ErrorAlmacen, Limite, MarcaId, OportunidadId, UsuarioId};
use std::future::Future;
use time::OffsetDateTime;
use uuid::Uuid;

/// Declara un id con tipo propio sobre un `Uuid`, para que el compilador no deje confundir un producto con un pedido.
macro_rules! id {
    ($nombre:ident, $que:literal) => {
        #[doc = concat!("Id de ", $que, ". Lo genera la base con `uuidv7()`.")]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $nombre(Uuid);

        impl $nombre {
            /// Envuelve un `Uuid` que ya existe (de la base o de la ruta HTTP).
            pub const fn desde(uuid: Uuid) -> Self {
                Self(uuid)
            }

            /// Devuelve el `Uuid` de adentro, para guardarlo o enviarlo.
            pub const fn valor(self) -> Uuid {
                self.0
            }
        }
    };
}

id!(ProductoId, "un producto");
id!(PedidoId, "un pedido");
id!(ItemPedidoId, "un ítem de un pedido");
id!(PagoId, "un pago");
id!(ReembolsoId, "un reembolso");
id!(EnlacePagoId, "un enlace de pago");

/// Por qué falló una operación de ventas pedida por otro módulo.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorVentasApi {
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    #[error("la empresa está suspendida")]
    EmpresaSuspendida,
    /// Un dato no cumple su regla (monto, moneda, cantidad, nombre): reintentar no lo arregla.
    #[error("{campo}: {motivo}")]
    DatoInvalido { campo: String, motivo: String },
    /// Lo que se quiere cambiar ya cambió desde que se leyó (por ejemplo, el nombre del producto ya no es el de «antes»).
    #[error("{0} cambió desde que se leyó")]
    Conflicto(&'static str),
    /// El producto, la marca, el contacto o la oportunidad no existe en la empresa (uno de otra empresa tampoco existe aquí).
    #[error("{0} no existe")]
    NoExiste(&'static str),
    /// La base no respondió: se puede reintentar.
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Un producto de tipo evento por crear. Nace «a la venta»: el evento ya está publicado cuando se inscribe gente.
#[derive(Debug, Clone)]
pub struct NuevoProductoDeEvento {
    pub marca: MarcaId,
    pub responsable: Option<UsuarioId>,
    pub nombre: String,
    pub precio_centimos: i64,
    pub moneda: String,
}

/// Cambiar el nombre, el precio o los dos de un producto, cada uno como (antes, después): solo se compara y se cambia lo que viene.
/// Si el producto ya no está como `antes`, el cambio es un conflicto y no se aplica.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdicionDeProducto {
    pub nombre: Option<(String, String)>,
    pub precio_centimos: Option<(i64, i64)>,
}

/// Una línea de un pedido por crear. Sin precio, se cobra el precio de lista del producto de ese día.
#[derive(Debug, Clone)]
pub struct ItemNuevo {
    pub producto: ProductoId,
    pub cantidad: u32,
    pub precio_unitario_centimos: Option<i64>,
    pub descuento_centimos: i64,
}

/// El pedido de una inscripción por crear.
#[derive(Debug, Clone)]
pub struct PedidoNuevo {
    pub contacto: ContactoId,
    pub oportunidad: Option<OportunidadId>,
    pub creado_por: Option<UsuarioId>,
    pub moneda: String,
    pub items: Vec<ItemNuevo>,
}

/// El pedido creado y los ids de sus ítems, en el orden en que se pidieron: la inscripción guarda el de su ítem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PedidoCreado {
    pub pedido: PedidoId,
    pub items: Vec<ItemPedidoId>,
    pub total_centimos: i64,
}

/// De qué ítem quiere eventos el cobro y con qué reglas de su lado: la separación (`eventos.porcentaje_separacion`) y el límite
/// de pago (`inscripciones.limite_pago`) viven en eventos, así que los trae quien pregunta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreguntaDeCobro {
    pub item: ItemPedidoId,
    pub porcentaje_separacion: u8,
    pub limite_pago: Option<OffsetDateTime>,
}

/// Cómo va el cobro de un pedido; se calcula, no se guarda.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoDeCobro {
    Pendiente,
    Parcial,
    Vencido,
    Pagado,
}

/// En qué punto de la cobranza está.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EtapaDeCobranza {
    PorEnviar,
    EnlaceEnviado,
    Parcial,
    Vencido,
    Cobrado,
}

/// Lo que una persona debe atender en un pedido (pestaña «Automáticos»). Un cobro normal no tiene.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExcepcionLeida {
    /// Dos pagos iguales que juntos pasan el total: se devuelve el repetido (`pago`) con un reembolso.
    Duplicado { pago: PagoId, monto_centimos: i64 },
    /// Lo pagado no es ni el total ni la separación: se pide la diferencia con un enlace.
    MontoDistinto {
        pagado_centimos: i64,
        total_centimos: i64,
    },
    /// El pedido se anuló con dinero cobrado que aún no se pidió devolver: se devuelve con un reembolso.
    PedidoAnulado { pagado_centimos: i64 },
}

/// Un pago del pedido, como lo muestran «Por evento» y «Automáticos»: los confirmados por pasarela son los aprobados con vía
/// `niubiz` o `hotmart`; las capturas por revisar traen su `comprobante` (el archivo de la captura).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PagoLeido {
    pub id: PagoId,
    /// `niubiz`, `hotmart`, `yape` o `transferencia`.
    pub via: String,
    pub monto_centimos: i64,
    /// `por_revisar`, `aprobado` o `rechazado`.
    pub estado: String,
    pub recibido_en: OffsetDateTime,
    pub comprobante: Option<Uuid>,
    /// Lo que ya se pidió devolver de este pago (reembolsos aprobados o no).
    pub reembolsado_centimos: i64,
}

/// El cobro del pedido de un ítem. El total y lo pagado son los del PEDIDO entero (los pagos son del pedido, no del ítem).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CobroLeido {
    pub item: ItemPedidoId,
    pub pedido: PedidoId,
    /// `PEN` o `USD`.
    pub moneda: String,
    pub total_centimos: i64,
    pub pagado_centimos: i64,
    pub saldo_centimos: i64,
    pub estado: EstadoDeCobro,
    pub etapa: EtapaDeCobranza,
    /// Si ya se envió algún enlace de pago, y cuántos hay registrados (con uno sin enviar, «enlace pedido»).
    pub enlace_enviado: bool,
    pub enlaces: u32,
    pub excepcion: Option<ExcepcionLeida>,
    /// Todos los pagos del pedido, del más viejo al más nuevo.
    pub pagos: Vec<PagoLeido>,
}

/// Un producto tal como lo leen otros módulos y las listas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductoLeido {
    pub id: ProductoId,
    pub marca: MarcaId,
    pub responsable: Option<UsuarioId>,
    pub nombre: String,
    /// `evento`, `curso`, `servicio` o `contenido_digital`.
    pub tipo: String,
    pub precio_centimos: i64,
    /// `PEN` o `USD`.
    pub moneda: String,
    /// `borrador`, `a_la_venta` o `cerrado`.
    pub estado: String,
}

/// «¿Compró este contacto, después de `despues_de`, algo distinto del `evento`?»: el contacto tiene un pedido con un pago
/// aprobado, de un producto distinto, registrado después.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompraPosterior {
    pub evento: ProductoId,
    pub contacto: ContactoId,
    pub despues_de: OffsetDateTime,
}

/// Una devolución pedida que nadie aprobó ni rechazó todavía, con quién pagó y qué compró.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReembolsoPorAprobar {
    pub id: ReembolsoId,
    pub pago: PagoId,
    pub contacto: ContactoId,
    /// Lo que compró con ese pedido: en una inscripción, el evento.
    pub producto: ProductoId,
    pub nombre_producto: String,
    pub monto_centimos: i64,
    /// `PEN` o `USD`.
    pub moneda: String,
    pub motivo: String,
    /// Quién la pidió: no puede aprobarla ni rechazarla.
    pub solicitado_por: UsuarioId,
    pub solicitado_en: OffsetDateTime,
}

/// Consultas que otros módulos pueden pedirle a ventas. Solo leen.
pub trait ConsultaVentas: Send + Sync {
    /// ¿Existe el producto y es de esa empresa? Uno de otra empresa responde `false`.
    fn existe_producto(
        &self,
        empresa: EmpresaId,
        producto: ProductoId,
    ) -> impl Future<Output = Result<bool, ErrorVentasApi>> + Send;

    /// El cobro de varios ítems en una sola consulta (sin N+1), a la hora `ahora`. Un ítem que no existe en la empresa no
    /// aparece en la respuesta. Trae la excepción, los pagos y los enlaces, para armar las vistas de pagos sin más viajes.
    fn cobros_de_items(
        &self,
        empresa: EmpresaId,
        preguntas: &[PreguntaDeCobro],
        ahora: OffsetDateTime,
    ) -> impl Future<Output = Result<Vec<CobroLeido>, ErrorVentasApi>> + Send;

    /// Productos por id, en un solo viaje. Los que no existen en la empresa no vienen.
    fn productos_de_ids(
        &self,
        empresa: EmpresaId,
        ids: &[ProductoId],
    ) -> impl Future<Output = Result<Vec<ProductoLeido>, ErrorVentasApi>> + Send;

    /// Productos de una clase (`tipo`, por ejemplo `evento`) de las marcas dadas (`None` = todas), del más nuevo al más viejo.
    /// Con eso eventos filtra sus consultas por las marcas que ve la persona.
    fn productos_por_marcas(
        &self,
        empresa: EmpresaId,
        tipo: &str,
        marcas: Option<&[MarcaId]>,
    ) -> impl Future<Output = Result<Vec<ProductoLeido>, ErrorVentasApi>> + Send;

    /// De esas preguntas, las que se cumplen (un solo viaje para todas).
    fn compraron_despues(
        &self,
        empresa: EmpresaId,
        preguntas: &[CompraPosterior],
    ) -> impl Future<Output = Result<Vec<CompraPosterior>, ErrorVentasApi>> + Send;

    /// Las devoluciones por aprobar de los pedidos cuyos productos son TODOS de las marcas dadas (`None` = todas), primero la que
    /// más espera y hasta `limite`. Un solo viaje.
    fn reembolsos_por_aprobar(
        &self,
        empresa: EmpresaId,
        marcas: Option<&[MarcaId]>,
        limite: Limite,
    ) -> impl Future<Output = Result<Vec<ReembolsoPorAprobar>, ErrorVentasApi>> + Send;
}
