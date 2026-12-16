//! Lo pagado una vez descontadas las devoluciones. Una devolución aprobada baja lo pagado (ya se devolvió el dinero); una solo
//! registrada aún no lo baja, pero ya deja de contar para las excepciones (aclarado 9 de la spec 020).

use crate::error::ErrorVentas;
use crate::monto::{Moneda, Monto};
use crate::pago::Pago;
use crate::reembolso::Reembolso;
use uuid::Uuid;

/// Lo pagado de un pedido en sus dos lecturas.
pub(crate) struct Neto {
    /// Σ pagos aprobados − Σ reembolsos aprobados: lo que de verdad quedó cobrado.
    pub pagado: Monto,
    /// Σ pagos aprobados − Σ reembolsos registrados (aprobados o no): lo que se vigila para las excepciones.
    pub proyectado: Monto,
    /// Los pagos aprobados con su monto ya sin lo devuelto o por devolver; los que quedan en cero no están.
    pub efectivos: Vec<(Uuid, Monto)>,
}

/// Calcula el neto. Cada reembolso debe ser de un pago aprobado de la lista y todos juntos no pueden pasar del pago; si no, es
/// un error. Lo usa [`crate::Cobro::calcular`].
pub(crate) fn neto(moneda: Moneda, pagos: &[Pago], reembolsos: &[Reembolso]) -> Result<Neto, ErrorVentas> {
    for r in reembolsos {
        match pagos.iter().find(|p| p.id() == r.pago()) {
            None => {
                return Err(ErrorVentas::dato(
                    "reembolsos",
                    "un reembolso no es de ningún pago del pedido",
                ));
            }
            Some(p) if !p.cuenta() => return Err(ErrorVentas::PagoNoAprobado),
            Some(_) => {}
        }
    }
    let mut neto = Neto {
        pagado: Monto::cero(moneda),
        proyectado: Monto::cero(moneda),
        efectivos: vec![],
    };
    for pago in pagos.iter().filter(|p| p.cuenta()) {
        let suyos = || reembolsos.iter().filter(|r| r.pago() == pago.id());
        let registrado = suma(suyos().map(Reembolso::monto), moneda)?;
        let devuelto = suma(
            suyos().filter(|r| r.aprobado().is_some()).map(Reembolso::monto),
            moneda,
        )?;
        let efectivo = pago
            .monto()
            .restar(registrado)
            .map_err(|_| ErrorVentas::ReembolsoExcedido)?;
        neto.pagado = neto.pagado.sumar(pago.monto().restar(devuelto)?)?;
        neto.proyectado = neto.proyectado.sumar(efectivo)?;
        if !efectivo.es_cero() {
            neto.efectivos.push((pago.id(), efectivo));
        }
    }
    Ok(neto)
}

/// Suma montos de la `moneda`; sin montos da cero.
fn suma(mut montos: impl Iterator<Item = Monto>, moneda: Moneda) -> Result<Monto, ErrorVentas> {
    montos.try_fold(Monto::cero(moneda), Monto::sumar)
}
