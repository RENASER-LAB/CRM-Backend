//! Lo único de ventas que otros módulos (eventos) pueden usar: crear el producto de un evento, saber si un producto existe,
//! crear el pedido de una inscripción y leer el cobro de varios ítems de una sola vez. Ninguna operación recibe un actor: quien
//! llama ya decidió el permiso (igual que `seguimiento-api`). No lleva tipos de infraestructura ni de dominio: los montos van en
//! céntimos (`numeric(12,2)` × 100) y la moneda como su código («PEN» o «USD»).

use kernel::{ContactoId, EmpresaId, ErrorAlmacen, MarcaId, OportunidadId, UsuarioId};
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

/// El cobro del pedido de un ítem. El total y lo pagado son los del PEDIDO entero (los pagos son del pedido, no del ítem).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CobroLeido {
    pub item: ItemPedidoId,
    pub pedido: PedidoId,
    pub total_centimos: i64,
    pub pagado_centimos: i64,
    pub saldo_centimos: i64,
    pub estado: EstadoDeCobro,
    pub etapa: EtapaDeCobranza,
}

/// Comandos que otros módulos pueden pedirle a ventas. La implementa el servicio de ventas y la conecta `apps/api`.
pub trait VentasParaEventos: Send + Sync {
    /// Crea un producto de tipo evento, a la venta, en la moneda y con el precio dados. Deja su fila de auditoría (autor: el
    /// sistema). La marca tiene que ser de la empresa.
    fn crear_producto_de_evento(
        &self,
        empresa: EmpresaId,
        producto: NuevoProductoDeEvento,
    ) -> impl Future<Output = Result<ProductoId, ErrorVentasApi>> + Send;

    /// Crea el pedido de una inscripción con sus ítems, en una transacción, con su auditoría. Los productos tienen que ser de
    /// la empresa y estar a la venta; el contacto (y la oportunidad, si se dice, que debe ser de ese contacto) también.
    fn crear_pedido(
        &self,
        empresa: EmpresaId,
        pedido: PedidoNuevo,
    ) -> impl Future<Output = Result<PedidoCreado, ErrorVentasApi>> + Send;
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
    /// aparece en la respuesta. No trae excepciones: esas las lista la pestaña de pagos.
    fn cobros_de_items(
        &self,
        empresa: EmpresaId,
        preguntas: &[PreguntaDeCobro],
        ahora: OffsetDateTime,
    ) -> impl Future<Output = Result<Vec<CobroLeido>, ErrorVentasApi>> + Send;
}
