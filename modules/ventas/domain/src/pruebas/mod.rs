//! Ayudas de las pruebas del dominio de ventas y la lista de sus archivos. Los casos de cobro son los de
//! `crm-prototipo/scripts/probar-pagos.mjs`: precio S/ 280, hoy 2026-12-07 y límites 2026-12-12 (pendiente) y 2026-12-01 (vencido).

mod captura;
mod cobro;
mod devoluciones;
mod estado;
mod excepciones;
mod medios;
mod monto;
mod pagina;
mod pedido;
mod producto;
mod reembolso;
mod transiciones;

use crate::{Cobro, Moneda, Monto, Pago, Separacion, Via};
use kernel::UsuarioId;
use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};
use uuid::Uuid;

/// Precio del frontend: S/ 280 en céntimos.
pub(super) const PRECIO: i64 = 28_000;

/// El instante `año-mes-día hora:minuto` en Lima (UTC-5), sin la macro `datetime!` (pide un `feature` no aprobado).
pub(super) fn lima(anio: i32, mes: u8, dia: u8, hora: u8, minuto: u8) -> OffsetDateTime {
    let fecha = Date::from_calendar_date(anio, Month::try_from(mes).unwrap(), dia).unwrap();
    let momento = PrimitiveDateTime::new(fecha, Time::from_hms(hora, minuto, 0).unwrap());
    momento.assume_offset(UtcOffset::from_hms(-5, 0, 0).unwrap())
}

/// «Hoy» del frontend: 2026-12-07 a mediodía.
pub(super) fn hoy() -> OffsetDateTime {
    lima(2026, 12, 7, 12, 0)
}

/// Un monto en soles, en céntimos.
pub(super) fn pen(centimos: i64) -> Monto {
    Monto::nuevo(centimos, Moneda::Pen).unwrap()
}

/// Una persona de prueba.
pub(super) fn persona(n: u128) -> UsuarioId {
    UsuarioId::desde(Uuid::from_u128(n))
}

/// Un pago que llegó por `via`; las capturas nacen por revisar y las de pasarela, aprobadas.
pub(super) fn pago(n: u128, via: Via, centimos: i64) -> Pago {
    Pago::recibir(Uuid::from_u128(n), via, pen(centimos), hoy())
}

/// Un pago de pasarela (aprobado al llegar).
pub(super) fn pasarela(n: u128, centimos: i64) -> Pago {
    pago(n, Via::Niubiz, centimos)
}

/// Una captura de Yape ya validada.
pub(super) fn yape_validado(n: u128, centimos: i64) -> Pago {
    let mut p = pago(n, Via::Yape, centimos);
    p.aprobar(persona(1), hoy()).unwrap();
    p
}

/// Una captura de Yape rechazada.
pub(super) fn yape_rechazado(n: u128, centimos: i64) -> Pago {
    let mut p = pago(n, Via::Yape, centimos);
    p.rechazar(persona(1), hoy()).unwrap();
    p
}

/// El cobro de S/ 280 con la separación del 50 % del frontend y el límite dado.
pub(super) fn cobro(pagos: &[Pago], limite: Option<OffsetDateTime>) -> Cobro {
    Cobro::calcular(pen(PRECIO), pagos, &[], Separacion::nueva(50).unwrap(), limite).unwrap()
}

/// El límite que aún no pasó (2026-12-12).
pub(super) fn limite_vigente() -> Option<OffsetDateTime> {
    Some(lima(2026, 12, 12, 0, 0))
}

/// El límite que ya pasó (2026-12-01).
pub(super) fn limite_pasado() -> Option<OffsetDateTime> {
    Some(lima(2026, 12, 1, 0, 0))
}
