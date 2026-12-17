//! Las excepciones de cobro que atiende una persona: un pago repetido y un monto que no es ni el total ni la separación.

use crate::cobro::Separacion;
use crate::error::ErrorVentas;
use crate::monto::{Moneda, Monto};
use uuid::Uuid;

/// Lo que el asesor debe resolver en un pedido. Un cobro normal no tiene excepción.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Excepcion {
    /// Dos pagos iguales que juntos pasan el total: se devuelve el repetido con un reembolso.
    Duplicado { pago: Uuid, monto: Monto },
    /// Lo pagado no es ni el total ni la separación: se pide la diferencia con un enlace de pago.
    MontoDistinto { pagado: Monto, total: Monto },
    /// El pedido se anuló (se canceló su inscripción) con dinero cobrado que aún no se pidió devolver: se devuelve con un
    /// reembolso (aclarado 22 de la spec 020).
    PedidoAnulado { pagado: Monto },
}

/// Un pago aprobado con lo que ya se pidió devolver de él (reembolsos aprobados o no). Es un dato plano para detectar excepciones
/// sin cargar entidades: lo arman [`crate::Cobro::calcular`] y las consultas de cobro que leen cifras de la base.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PagoNeto {
    pub id: Uuid,
    pub monto: Monto,
    pub registrado: Monto,
}

/// Busca la excepción de un pedido con lo que queda de cada pago aprobado (sin lo devuelto ni lo por devolver). Una devolución
/// registrada deja de contar el pago repetido, así que la alerta desaparece sin esperar su aprobación. Los `pagos` van en orden
/// de llegada y solo son los aprobados; un reembolso mayor que su pago es un error. Lo usan [`crate::Cobro::calcular`] y las
/// consultas de cobro.
pub fn excepcion_de(
    total: Monto,
    separacion: Separacion,
    pagos: &[PagoNeto],
) -> Result<Option<Excepcion>, ErrorVentas> {
    let mut proyectado = Monto::cero(total.moneda());
    let mut efectivos = Vec::with_capacity(pagos.len());
    for p in pagos {
        let efectivo = p
            .monto
            .restar(p.registrado)
            .map_err(|_| ErrorVentas::ReembolsoExcedido)?;
        proyectado = proyectado.sumar(efectivo)?;
        if !efectivo.es_cero() {
            efectivos.push((p.id, efectivo));
        }
    }
    let minimo = total.porcentaje_hacia_arriba(separacion.porcentaje())?;
    Ok(detectar(total, proyectado, minimo, &efectivos))
}

/// La excepción de un pedido anulado: lo que queda de sus pagos aprobados sin lo devuelto ni lo por devolver. Si queda algo, es
/// [`Excepcion::PedidoAnulado`]; si ya se pidió devolver todo, no hay excepción. Los `pagos` son solo los aprobados. Lo usan
/// las consultas de cobro en lugar de [`excepcion_de`] cuando el pedido está anulado.
pub fn excepcion_de_anulado(moneda: Moneda, pagos: &[PagoNeto]) -> Result<Option<Excepcion>, ErrorVentas> {
    let mut queda = Monto::cero(moneda);
    for p in pagos {
        let efectivo = p
            .monto
            .restar(p.registrado)
            .map_err(|_| ErrorVentas::ReembolsoExcedido)?;
        queda = queda.sumar(efectivo)?;
    }
    Ok((!queda.es_cero()).then_some(Excepcion::PedidoAnulado { pagado: queda }))
}

/// Busca la excepción con lo ya calculado: primero el duplicado (el pago que repite el monto de uno anterior, si lo pagado pasa
/// el total) y, si no hay, el monto distinto. Lo usa [`excepcion_de`].
fn detectar(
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
