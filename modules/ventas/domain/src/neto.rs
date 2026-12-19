//! Lo pagado una vez descontadas las devoluciones. Una devolución aprobada baja lo pagado (ya se devolvió el dinero); una solo
//! registrada aún no lo baja, pero ya deja de contar para las excepciones (aclarado 9 de la spec 020).

use crate::error::ErrorVentas;
use crate::excepciones::PagoNeto;
use crate::monto::{Moneda, Monto};
use crate::pago::Pago;
use crate::reembolso::Reembolso;

/// Lo pagado de un pedido: lo cobrado de verdad y, de cada pago aprobado, lo que ya se pidió devolver.
pub(crate) struct Neto {
    /// Σ pagos aprobados − Σ reembolsos aprobados: lo que de verdad quedó cobrado.
    pub pagado: Monto,
    /// Cada pago aprobado con lo que se pidió devolver (aprobado o no): de ahí salen las excepciones.
    pub netos: Vec<PagoNeto>,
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
        netos: vec![],
    };
    for pago in pagos.iter().filter(|p| p.cuenta()) {
        let suyos = || reembolsos.iter().filter(|r| r.pago() == pago.id() && r.vigente());
        let registrado = suma(suyos().map(Reembolso::monto), moneda)?;
        let devuelto = suma(
            suyos().filter(|r| r.aprobado().is_some()).map(Reembolso::monto),
            moneda,
        )?;
        neto.pagado = neto.pagado.sumar(pago.monto().restar(devuelto)?)?;
        neto.netos.push(PagoNeto {
            id: pago.id(),
            monto: pago.monto(),
            registrado,
        });
    }
    Ok(neto)
}

/// Suma montos de la `moneda`; sin montos da cero.
fn suma(mut montos: impl Iterator<Item = Monto>, moneda: Moneda) -> Result<Monto, ErrorVentas> {
    montos.try_fold(Monto::cero(moneda), Monto::sumar)
}
