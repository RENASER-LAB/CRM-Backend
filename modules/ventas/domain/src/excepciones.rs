//! Las excepciones de cobro que atiende una persona: un pago repetido y un monto que no es ni el total ni la separación.

use crate::monto::Monto;
use uuid::Uuid;

/// Lo que el asesor debe resolver en un pedido. Un cobro normal no tiene excepción.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Excepcion {
    /// Dos pagos iguales que juntos pasan el total: se devuelve el repetido con un reembolso.
    Duplicado { pago: Uuid, monto: Monto },
    /// Lo pagado no es ni el total ni la separación: se pide la diferencia con un enlace de pago.
    MontoDistinto { pagado: Monto, total: Monto },
}

/// Busca la excepción de un cobro con lo que queda de cada pago aprobado (sin lo devuelto ni lo por devolver): primero el
/// duplicado (el pago que repite el monto de uno anterior, si lo pagado pasa el total) y, si no hay, el monto distinto. Una
/// devolución registrada deja de contar el pago repetido, así que la alerta desaparece sin esperar su aprobación. Lo usa
/// [`crate::Cobro::calcular`].
pub(crate) fn detectar(
    total: Monto,
    proyectado: Monto,
    separacion_minima: Monto,
    efectivos: &[(Uuid, Monto)],
) -> Option<Excepcion> {
    if proyectado.centimos() > total.centimos()
        && let Some((pago, monto)) = pago_repetido(efectivos)
    {
        return Some(Excepcion::Duplicado { pago, monto });
    }
    let es_normal = [total, separacion_minima].contains(&proyectado);
    if proyectado.centimos() > 0 && !es_normal {
        return Some(Excepcion::MontoDistinto {
            pagado: proyectado,
            total,
        });
    }
    None
}

/// El primer pago cuyo monto ya había llegado antes en otro pago.
fn pago_repetido(efectivos: &[(Uuid, Monto)]) -> Option<(Uuid, Monto)> {
    efectivos
        .iter()
        .enumerate()
        .find(|(i, (_, monto))| efectivos[..*i].iter().any(|(_, antes)| antes == monto))
        .map(|(_, e)| *e)
}
