//! Pagado y saldo (020-V2). Frontend: `pagado` y `saldo` de `reglas.ts` («una captura sin validar no cuenta» y «con la validada
//! es pagado» de la prueba «estado»).

use super::{PRECIO, cobro, pasarela, pen, yape_rechazado, yape_validado};
use crate::{Cobro, ErrorVentas, Moneda, Monto, Pago, Separacion, Via};

#[test]
fn pagado_suma_solo_los_aprobados() {
    // Aceptación: 020-V2
    let pagos = [
        pasarela(1, 14_000),
        super::pago(2, Via::Yape, 5_000),
        yape_rechazado(3, 7_000),
        yape_validado(4, 2_000),
        super::pago(5, Via::Transferencia, 1_000),
    ];
    let c = cobro(&pagos, None);
    assert_eq!(
        c.pagado(),
        pen(16_000),
        "pasarela 140 + yape validado 20; por revisar y rechazado no cuentan"
    );
    assert_eq!(c.saldo(), pen(12_000));
}

#[test]
fn una_captura_por_revisar_no_cuenta_y_validada_si() {
    // Aceptación: 020-V2
    // Frontend: «una captura sin validar no cuenta» / «con revision validado es pagado».
    let sin_validar = super::pago(1, Via::Yape, PRECIO);
    assert_eq!(cobro(&[sin_validar], None).pagado(), pen(0));
    assert_eq!(cobro(&[yape_validado(1, PRECIO)], None).pagado(), pen(PRECIO));
}

#[test]
fn sin_pagos_el_saldo_es_el_total() {
    // Aceptación: 020-V2
    let c = cobro(&[], None);
    assert_eq!(c.pagado(), pen(0));
    assert_eq!(c.saldo(), pen(PRECIO));
    assert_eq!(c.total(), pen(PRECIO));
}

#[test]
fn el_saldo_nunca_es_negativo() {
    // Aceptación: 020-V2
    assert_eq!(
        cobro(&[pasarela(1, PRECIO)], None).saldo(),
        pen(0),
        "borde: justo el total"
    );
    assert_eq!(
        cobro(&[pasarela(1, PRECIO), pasarela(2, PRECIO)], None).saldo(),
        pen(0),
        "pagó de más"
    );
}

#[test]
fn un_pago_en_otra_moneda_es_un_error() {
    // Aceptación: 020-V2
    let dolares = Pago::recibir(
        uuid::Uuid::from_u128(9),
        Via::Niubiz,
        Monto::nuevo(100, Moneda::Usd).unwrap(),
        super::hoy(),
    );
    let resultado = Cobro::calcular(pen(PRECIO), &[dolares], &[], Separacion::nueva(50).unwrap(), None);
    assert_eq!(
        resultado,
        Err(ErrorVentas::MonedaDistinta {
            izquierda: "PEN",
            derecha: "USD"
        })
    );
}

#[test]
fn la_separacion_pasa_de_100_no_se_construye() {
    // Aceptación: 020-V3
    assert!(Separacion::nueva(0).is_ok());
    assert!(Separacion::nueva(100).is_ok());
    assert_eq!(
        Separacion::nueva(101),
        Err(ErrorVentas::dato(
            "porcentaje_separacion",
            "debe estar entre 0 y 100"
        ))
    );
}

#[test]
fn la_separacion_minima_es_el_porcentaje_del_total() {
    // Aceptación: 020-V3
    assert_eq!(cobro(&[], None).separacion_minima(), pen(14_000));
    let tres_cuartos = Cobro::calcular(pen(PRECIO), &[], &[], Separacion::nueva(75).unwrap(), None).unwrap();
    assert_eq!(tres_cuartos.separacion_minima(), pen(21_000));
}
