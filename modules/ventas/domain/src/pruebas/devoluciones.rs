//! Las devoluciones dentro del cobro (aclarado 9 de la spec 020): la alerta de duplicado se apaga al REGISTRAR el reembolso y lo
//! pagado baja al APROBARLO. Frontend: `devolverPago` de la prueba «acciones» (devolver el pago repetido resuelve la excepción).

use super::{PRECIO, hoy, limite_vigente, pasarela, pen, persona, yape_rechazado};
use crate::{Cobro, ErrorVentas, EstadoCobro, Excepcion, Pago, Reembolso, Separacion};

fn calcular(pagos: &[Pago], reembolsos: &[Reembolso]) -> Cobro {
    Cobro::calcular(
        pen(PRECIO),
        pagos,
        reembolsos,
        Separacion::nueva(50).unwrap(),
        limite_vigente(),
    )
    .unwrap()
}

fn devolver(pago: &Pago, centimos: i64, aprobado: bool) -> Reembolso {
    let r = Reembolso::solicitar(pago, &[], pen(centimos), "Pagó dos veces", persona(1)).unwrap();
    let por = aprobado.then(|| (persona(2), hoy()));
    Reembolso::desde_guardado(
        r.pago(),
        r.monto(),
        r.motivo().to_owned(),
        r.solicitado_por(),
        por,
        None,
    )
}

fn dos_pagos() -> [Pago; 2] {
    [pasarela(1, 28_000), pasarela(2, 28_000)]
}

#[test]
fn sin_devolucion_el_duplicado_sigue_alertando() {
    // Aceptación: 020-V5
    let c = calcular(&dos_pagos(), &[]);
    assert_eq!(
        c.excepcion(),
        Some(Excepcion::Duplicado {
            pago: uuid::Uuid::from_u128(2),
            monto: pen(28_000)
        })
    );
    assert_eq!(c.pagado(), pen(56_000));
}

#[test]
fn registrar_la_devolucion_apaga_la_alerta_pero_no_baja_lo_pagado() {
    // Aceptación: 020-V5
    let pagos = dos_pagos();
    let c = calcular(&pagos, &[devolver(&pagos[1], 28_000, false)]);
    assert_eq!(c.excepcion(), None, "ni duplicado ni un falso «monto distinto»");
    assert_eq!(c.pagado(), pen(56_000), "el dinero aún no se devolvió");
    assert_eq!(c.estado(hoy()), EstadoCobro::Pagado);
}

#[test]
fn aprobar_la_devolucion_baja_lo_pagado_y_queda_pagado_sin_excepcion() {
    // Aceptación: 020-V2
    let pagos = dos_pagos();
    let c = calcular(&pagos, &[devolver(&pagos[1], 28_000, true)]);
    assert_eq!(c.pagado(), pen(28_000));
    assert_eq!(c.saldo(), pen(0));
    assert_eq!(c.estado(hoy()), EstadoCobro::Pagado);
    assert_eq!(c.excepcion(), None);
}

#[test]
fn devolver_el_primero_de_los_dos_tambien_resuelve() {
    // Aceptación: 020-V5
    let pagos = dos_pagos();
    assert_eq!(
        calcular(&pagos, &[devolver(&pagos[0], 28_000, false)]).excepcion(),
        None
    );
}

#[test]
fn una_devolucion_parcial_no_apaga_la_alerta() {
    // Aceptación: 020-V5
    let pagos = dos_pagos();
    let c = calcular(&pagos, &[devolver(&pagos[1], 10_000, false)]);
    assert_eq!(
        c.excepcion(),
        Some(Excepcion::MontoDistinto {
            pagado: pen(46_000),
            total: pen(PRECIO)
        })
    );
}

#[test]
fn devolver_un_pago_de_monto_distinto_deja_de_alertar_al_registrarse() {
    // Aceptación: 020-V5
    let pagos = [pasarela(1, 25_000)];
    assert!(calcular(&pagos, &[]).excepcion().is_some());
    assert_eq!(
        calcular(&pagos, &[devolver(&pagos[0], 25_000, false)]).excepcion(),
        None
    );
}

#[test]
fn aprobar_una_devolucion_total_deja_pendiente_lo_que_se_devolvio() {
    // Aceptación: 020-V2
    let pagos = [pasarela(1, 28_000)];
    let c = calcular(&pagos, &[devolver(&pagos[0], 28_000, true)]);
    assert_eq!(c.pagado(), pen(0));
    assert_eq!(c.saldo(), pen(PRECIO));
    assert_eq!(c.estado(hoy()), EstadoCobro::Pendiente);
}

#[test]
fn un_reembolso_de_un_pago_ajeno_o_no_aprobado_es_un_error() {
    // Aceptación: 020-V7
    let pagos = dos_pagos();
    let ajeno = devolver(&pasarela(9, 28_000), 100, false);
    let separacion = Separacion::nueva(50).unwrap();
    let r = Cobro::calcular(pen(PRECIO), &pagos, &[ajeno], separacion, None);
    assert_eq!(
        r,
        Err(ErrorVentas::dato(
            "reembolsos",
            "un reembolso no es de ningún pago del pedido"
        ))
    );
    let rechazado = yape_rechazado(5, 28_000);
    let guardado = Reembolso::desde_guardado(rechazado.id(), pen(100), "x".into(), persona(1), None, None);
    assert_eq!(
        Cobro::calcular(pen(PRECIO), &[rechazado], &[guardado], separacion, None),
        Err(ErrorVentas::PagoNoAprobado)
    );
}

#[test]
fn los_reembolsos_que_suman_mas_que_el_pago_son_un_error() {
    // Aceptación: 020-V7
    let pagos = [pasarela(1, 28_000)];
    let uno = devolver(&pagos[0], 20_000, false);
    let dos = devolver(&pagos[0], 20_000, false);
    let r = Cobro::calcular(
        pen(PRECIO),
        &pagos,
        &[uno, dos],
        Separacion::nueva(50).unwrap(),
        None,
    );
    assert_eq!(r, Err(ErrorVentas::ReembolsoExcedido));
}

/// Un pago aprobado con lo ya pedido devolver, como lo leen las consultas de cobro.
fn neto(n: u128, monto: i64, registrado: i64) -> crate::PagoNeto {
    crate::PagoNeto {
        id: uuid::Uuid::from_u128(n),
        monto: pen(monto),
        registrado: pen(registrado),
    }
}

#[test]
fn la_excepcion_sale_igual_desde_cifras_planas_que_desde_entidades() {
    // Aceptación: 020-V5
    let sep = Separacion::nueva(50).unwrap();
    let total = pen(PRECIO);
    let de = |pagos: &[crate::PagoNeto]| crate::excepcion_de(total, sep, pagos).unwrap();
    assert_eq!(de(&[]), None);
    assert_eq!(de(&[neto(1, 28_000, 0)]), None, "pago completo");
    assert_eq!(de(&[neto(1, 14_000, 0)]), None, "separación");
    assert_eq!(
        de(&[neto(1, 28_000, 0), neto(2, 28_000, 0)]),
        Some(Excepcion::Duplicado {
            pago: uuid::Uuid::from_u128(2),
            monto: pen(28_000)
        })
    );
    assert_eq!(
        de(&[neto(1, 28_000, 0), neto(2, 28_000, 28_000)]),
        None,
        "el repetido ya tiene su devolución registrada"
    );
    assert_eq!(
        de(&[neto(1, 25_000, 0)]),
        Some(Excepcion::MontoDistinto {
            pagado: pen(25_000),
            total
        })
    );
    let excede = crate::excepcion_de(total, sep, &[neto(1, 100, 101)]);
    assert_eq!(excede, Err(ErrorVentas::ReembolsoExcedido));
}

#[test]
fn una_devolucion_rechazada_no_reserva_monto_ni_apaga_la_alerta() {
    // Aceptación: 020-V14
    let pagos = dos_pagos();
    let separacion = crate::Separacion::nueva(50).unwrap();
    let mut rechazada =
        Reembolso::solicitar(&pagos[1], &[], pagos[1].monto(), "Pagó dos veces", persona(1)).unwrap();
    rechazada.rechazar(persona(2), hoy(), "No era repetido").unwrap();
    let con_rechazo = Cobro::calcular(pen(PRECIO), &pagos, &[rechazada], separacion, None).unwrap();
    let sin_nada = Cobro::calcular(pen(PRECIO), &pagos, &[], separacion, None).unwrap();
    assert_eq!(
        con_rechazo.excepcion(),
        sin_nada.excepcion(),
        "la alerta vuelve como si no hubiera devolución"
    );
    assert_eq!(con_rechazo.pagado(), sin_nada.pagado());
}
