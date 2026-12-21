//! Lo que devuelven los casos de uso: texto y números planos, sin entidades del dominio (ARCH-03). Los montos van en céntimos.

use kernel::{MarcaId, UsuarioId};
use time::OffsetDateTime;
use ventas_api::{EnlacePagoId, ItemPedidoId, PagoId, PedidoId, ProductoId, ReembolsoId};
use ventas_domain::{CuentaBancaria, CuentaYape};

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

/// Lo que ve quien abre su enlace de pago. No lleva datos de la persona ni ids internos: quien tenga el enlace ve solo qué se cobra y
/// cómo pagarlo. Los medios vienen vacíos si ya no se puede pagar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaginaVista {
    pub estado: &'static str,
    pub marca: Option<String>,
    pub concepto: String,
    pub moneda: &'static str,
    pub por_pagar_centimos: i64,
    pub vence_en: Option<OffsetDateTime>,
    pub medios: Vec<&'static str>,
    pub yape: Option<YapeVista>,
    pub cuentas: Vec<CuentaVista>,
}

/// El Yape al que se paga.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YapeVista {
    pub celular: String,
    pub titular: String,
    /// Si la marca subió la imagen de su QR.
    pub tiene_qr: bool,
}

/// Una cuenta a la que se transfiere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CuentaVista {
    pub banco: String,
    pub numero: String,
    pub interbancario: Option<String>,
    pub titular: String,
}

/// Los ajustes de cobro de una marca o de toda la empresa, para editarlos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AjustesDeCobroVista {
    pub yape: Option<YapeVista>,
    pub cuentas: Vec<CuentaDeAjustes>,
    pub medios: Vec<&'static str>,
    /// Hay que mandarla al guardar; `None` si aún no hay nada guardado.
    pub version: Option<String>,
}

/// Una cuenta en los ajustes, con su moneda.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CuentaDeAjustes {
    pub moneda: &'static str,
    pub cuenta: CuentaVista,
}

impl From<&CuentaYape> for YapeVista {
    /// Copia el Yape; del QR solo se dice si hay. La usan la página y los ajustes.
    fn from(y: &CuentaYape) -> Self {
        Self {
            celular: y.celular().to_owned(),
            titular: y.titular().to_owned(),
            tiene_qr: y.qr().is_some(),
        }
    }
}

impl From<&CuentaBancaria> for CuentaVista {
    /// Copia la cuenta a texto plano. La usan la página y los ajustes.
    fn from(c: &CuentaBancaria) -> Self {
        Self {
            banco: c.banco().to_owned(),
            numero: c.numero().to_owned(),
            interbancario: c.interbancario().map(str::to_owned),
            titular: c.titular().to_owned(),
        }
    }
}
