//! Las excepciones de cobro que atiende una persona: un pago repetido y un monto que no es ni el total ni la separación.

use crate::monto::Monto;
use crate::pago::Pago;
use uuid::Uuid;

/// Lo que el asesor debe resolver en un pedido. Un cobro normal no tiene excepción.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Excepcion {
    /// Dos pagos iguales que juntos pasan el total: se devuelve el repetido con un reembolso.
    Duplicado { pago: Uuid, monto: Monto },
    /// Lo pagado no es ni el total ni la separación: se pide la diferencia con un enlace de pago.
    MontoDistinto { pagado: Monto, total: Monto },
}

/// Busca la excepción de un cobro, solo con pagos aprobados: primero el duplicado (el pago que repite el monto de uno
/// anterior, si lo pagado pasa el total) y, si no hay, el monto distinto. Lo usa [`crate::Cobro::calcular`].
pub(crate) fn detectar(
    total: Monto,
    pagado: Monto,
    separacion_minima: Monto,
    pagos: &[Pago],
) -> Option<Excepcion> {
    if pagado.centimos() > total.centimos()
        && let Some(repetido) = pago_repetido(pagos)
    {
        return Some(Excepcion::Duplicado {
            pago: repetido.id(),
            monto: repetido.monto(),
        });
    }
    let es_normal = [total, separacion_minima].contains(&pagado);
    if pagado.centimos() > 0 && !es_normal {
        return Some(Excepcion::MontoDistinto { pagado, total });
    }
    None
}

/// El primer pago aprobado cuyo monto ya había llegado antes en otro pago aprobado.
fn pago_repetido(pagos: &[Pago]) -> Option<&Pago> {
    let aprobados: Vec<&Pago> = pagos.iter().filter(|p| p.cuenta()).collect();
    aprobados
        .iter()
        .enumerate()
        .find(|(i, p)| aprobados[..*i].iter().any(|antes| antes.monto() == p.monto()))
        .map(|(_, p)| *p)
}
