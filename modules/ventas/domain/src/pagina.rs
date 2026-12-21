//! La página de pago de un enlace: su código, que no se adivina, y qué puede hacer la persona que lo abre (spec 029, R1). El estado
//! se calcula en cada visita y nunca se guarda, igual que [`Cobro`].

use crate::cobro::Cobro;
use crate::error::ErrorVentas;
use crate::monto::Monto;
use crate::pedido::EstadoPedido;
use std::fmt;
use time::OffsetDateTime;

/// Cuántos caracteres tiene el código de un enlace: 64 hexadecimales.
pub const LARGO_CODIGO: usize = 64;

/// El código opaco de una página de pago. Quien lo tiene puede ver y pagar ese enlace, así que no sale en las trazas.
#[derive(Clone, PartialEq, Eq)]
pub struct CodigoDePago(String);

impl CodigoDePago {
    /// Comprueba la forma del código (64 hexadecimales en minúscula). Otro texto no puede ser de ningún enlace: `None`.
    pub fn desde_texto(texto: &str) -> Option<Self> {
        let valido =
            texto.len() == LARGO_CODIGO && texto.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        valido.then(|| Self(texto.to_owned()))
    }

    /// El código, para buscarlo o para armar la dirección de su página.
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for CodigoDePago {
    /// Oculta el código: una traza no puede abrir la página de nadie.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CodigoDePago(…)")
    }
}

/// Qué encuentra la persona al abrir su enlace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoPagina {
    /// Puede pagar y subir su captura.
    PorPagar,
    /// Ya subió una captura y una persona del equipo la está revisando.
    EnRevision,
    /// Lo que cobraba el enlace ya está pagado.
    Pagado,
    /// Pasó el límite de pago.
    Vencido,
    /// El pedido se anuló.
    Anulado,
}

impl EstadoPagina {
    /// El texto que viaja por la API.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::PorPagar => "por_pagar",
            Self::EnRevision => "en_revision",
            Self::Pagado => "pagado",
            Self::Vencido => "vencido",
            Self::Anulado => "anulado",
        }
    }
}

/// Lo que hay que saber del enlace y de su pedido para decidir la página.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SituacionDelEnlace {
    /// Lo que cobra el enlace.
    pub monto: Monto,
    /// Σ de los pagos aprobados que se hicieron por este enlace, sin restar devoluciones: si se devolvió algo y hay que cobrarlo
    /// otra vez, el equipo manda otro enlace. Un pago que el equipo registró sin citar el enlace no cuenta aquí, pero sí baja el
    /// saldo: nunca se cobra más de lo que se debe.
    pub pagado_por_enlace: Monto,
    pub vence_en: Option<OffsetDateTime>,
    pub pedido: EstadoPedido,
    /// Si el pedido tiene una captura por revisar.
    pub por_revisar: bool,
}

/// La página en un momento: su estado y cuánto toca pagar (0 si no se puede pagar).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaginaDePago {
    estado: EstadoPagina,
    por_pagar: Monto,
}

impl PaginaDePago {
    /// Decide la página. Toca pagar lo que falta del enlace, sin pasar del saldo del pedido: un enlace por el total, con la
    /// separación ya pagada, cobra solo el resto. Anulado manda sobre todo; pagado y en revisión, sobre vencido: a quien ya
    /// pagó no se le dice que venció. Solo vence un pedido abierto: el confirmado ya pagó su separación y sigue pagando el saldo con el
    /// mismo enlace después del límite (dueño, 2026-12-21). Justo en el límite aún no vence, como en [`Cobro::estado`].
    pub fn calcular(
        s: SituacionDelEnlace,
        cobro: &Cobro,
        ahora: OffsetDateTime,
    ) -> Result<Self, ErrorVentas> {
        let falta = s.monto.restar_hasta_cero(s.pagado_por_enlace)?;
        let debe = if falta.comparar(cobro.saldo())?.is_gt() {
            cobro.saldo()
        } else {
            falta
        };
        let estado = if s.pedido == EstadoPedido::Anulado {
            EstadoPagina::Anulado
        } else if debe.es_cero() {
            EstadoPagina::Pagado
        } else if s.por_revisar {
            EstadoPagina::EnRevision
        } else if s.pedido == EstadoPedido::Abierto && s.vence_en.is_some_and(|limite| ahora > limite) {
            EstadoPagina::Vencido
        } else {
            EstadoPagina::PorPagar
        };
        let por_pagar = if estado == EstadoPagina::PorPagar {
            debe
        } else {
            Monto::cero(s.monto.moneda())
        };
        Ok(Self { estado, por_pagar })
    }

    /// El estado de la página.
    pub const fn estado(&self) -> EstadoPagina {
        self.estado
    }

    /// Cuánto toca pagar ahora.
    pub const fn por_pagar(&self) -> Monto {
        self.por_pagar
    }

    /// Exige que se pueda pagar; si no, dice por qué. La usa la captura que sube la persona.
    pub fn exigir_por_pagar(&self) -> Result<(), ErrorVentas> {
        let motivo = match self.estado {
            EstadoPagina::PorPagar => return Ok(()),
            EstadoPagina::EnRevision => "ya tiene una captura en revisión",
            EstadoPagina::Pagado => "ya está pagado",
            EstadoPagina::Vencido => "ya venció",
            EstadoPagina::Anulado => "es de un pedido anulado",
        };
        Err(ErrorVentas::dato("enlace", motivo))
    }
}
