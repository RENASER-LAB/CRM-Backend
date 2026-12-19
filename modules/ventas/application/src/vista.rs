//! Lo que devuelven los casos de uso: texto y números planos, sin entidades del dominio (ARCH-03). Los montos van en céntimos.

use kernel::{MarcaId, UsuarioId};
use time::OffsetDateTime;
use ventas_api::{EnlacePagoId, ItemPedidoId, PagoId, PedidoId, ProductoId, ReembolsoId};

/// Un producto como queda guardado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductoVista {
    pub id: ProductoId,
    pub marca_id: MarcaId,
    pub responsable_id: Option<UsuarioId>,
    pub nombre: String,
    pub tipo: &'static str,
    pub precio_centimos: i64,
    pub moneda: &'static str,
    pub estado: &'static str,
}

/// Un pedido recién creado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PedidoVista {
    pub id: PedidoId,
    pub items: Vec<ItemPedidoId>,
    pub moneda: &'static str,
    pub total_centimos: i64,
    pub estado: &'static str,
}

/// Un enlace de pago registrado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnlaceVista {
    pub id: EnlacePagoId,
    pub monto_centimos: i64,
    pub url: String,
}

/// Un pago registrado o revisado, con el estado en que quedó su pedido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PagoVista {
    pub id: PagoId,
    pub via: &'static str,
    pub monto_centimos: i64,
    pub estado: &'static str,
    pub pedido_confirmado: bool,
    pub recibido_en: OffsetDateTime,
}

/// Un reembolso registrado, aprobado o rechazado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReembolsoVista {
    pub id: ReembolsoId,
    pub pago_id: PagoId,
    pub monto_centimos: i64,
    pub aprobado: bool,
    pub rechazado: bool,
}

/// La imagen de una captura de pago con su tipo, listos para devolverse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturaVista {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
}
