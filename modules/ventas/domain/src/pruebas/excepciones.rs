//! Excepciones de cobro (020-V5). Frontend: prueba «excepciones: solo monto distinto, duplicado y captura de Yape…». La captura
//! de Yape sin revisar ya no es una excepción aquí: es un pago «por revisar» (su cola es la revisión de pagos).

use super::{PRECIO, cobro, pago, pasarela, pen, yape_rechazado, yape_validado};
use crate::{Excepcion, Via};

fn excepcion(pagos: &[crate::Pago]) -> Option<Excepcion> {
    cobro(pagos, None).excepcion()
}

#[test]
fn un_pago_normal_no_es_excepcion() {
    // Aceptación: 020-V5
    assert_eq!(excepcion(&[]), None, "sin pagos");
    assert_eq!(
        excepcion(&[pasarela(1, 28_000)]),
        None,
        "pago completo: lo resolvió la pasarela"
    );
    assert_eq!(
        excepcion(&[pasarela(1, 14_000)]),
        None,
        "separar con 50 % es normal"
    );
    assert_eq!(
        excepcion(&[pasarela(1, 14_000), pasarela(2, 14_000)]),
        None,
        "separación y saldo: suman justo el total"
    );
    assert_eq!(
        excepcion(&[
            pasarela(1, 14_000),
            pasarela(2, 14_000),
            yape_rechazado(3, 14_000)
        ]),
        None
    );
}

#[test]
fn monto_distinto_cuando_no_es_ni_el_total_ni_la_separacion() {
    // Aceptación: 020-V5
    let esperado = Excepcion::MontoDistinto {
        pagado: pen(25_000),
        total: pen(PRECIO),
    };
    assert_eq!(excepcion(&[pasarela(1, 25_000)]), Some(esperado));
    assert!(
        matches!(
            excepcion(&[pasarela(1, 14_001)]),
            Some(Excepcion::MontoDistinto { .. })
        ),
        "un céntimo sobre la separación"
    );
    assert!(
        matches!(
            excepcion(&[pasarela(1, 13_999)]),
            Some(Excepcion::MontoDistinto { .. })
        ),
        "un céntimo bajo la separación"
    );
}

#[test]
fn duplicado_es_el_segundo_pago_igual_cuando_juntos_pasan_el_total() {
    // Aceptación: 020-V5
    let esperado = Excepcion::Duplicado {
        pago: uuid::Uuid::from_u128(2),
        monto: pen(28_000),
    };
    assert_eq!(
        excepcion(&[pasarela(1, 28_000), pasarela(2, 28_000)]),
        Some(esperado)
    );
    let tres = excepcion(&[pasarela(1, 14_000), pasarela(2, 14_000), pasarela(3, 14_000)]);
    assert_eq!(
        tres,
        Some(Excepcion::Duplicado {
            pago: uuid::Uuid::from_u128(2),
            monto: pen(14_000)
        }),
        "140 × 3 pasa el total"
    );
}

#[test]
fn dos_pagos_iguales_que_no_pasan_el_total_no_son_duplicado() {
    // Aceptación: 020-V5
    assert_eq!(
        excepcion(&[pasarela(1, 14_000), pasarela(2, 14_000)]),
        None,
        "borde: suman justo el total"
    );
}

#[test]
fn el_duplicado_gana_sobre_el_monto_distinto() {
    // Aceptación: 020-V5
    // 100 + 100 + 100 = 300: pasa el total y no es ni el total ni la separación, pero se muestra el duplicado.
    let tres = excepcion(&[pasarela(1, 10_000), pasarela(2, 10_000), pasarela(3, 10_000)]);
    assert_eq!(
        tres,
        Some(Excepcion::Duplicado {
            pago: uuid::Uuid::from_u128(2),
            monto: pen(10_000)
        })
    );
    // Dos distintos que pasan el total: no hay repetido, así que es monto distinto.
    let distintos = excepcion(&[pasarela(1, 20_000), pasarela(2, 10_000)]);
    assert_eq!(
        distintos,
        Some(Excepcion::MontoDistinto {
            pagado: pen(30_000),
            total: pen(PRECIO)
        })
    );
}

#[test]
fn los_pagos_por_revisar_o_rechazados_no_cuentan_para_las_excepciones() {
    // Aceptación: 020-V5
    assert_eq!(
        excepcion(&[pago(1, Via::Yape, 28_000)]),
        None,
        "por revisar: aún no es pagado"
    );
    assert_eq!(
        excepcion(&[yape_rechazado(1, 28_000)]),
        None,
        "revisada ya no es excepción"
    );
    assert_eq!(
        excepcion(&[pasarela(1, 28_000), pago(2, Via::Yape, 28_000)]),
        None,
        "el segundo aún no cuenta"
    );
    assert_eq!(excepcion(&[pasarela(1, 28_000), yape_rechazado(2, 28_000)]), None);
}

#[test]
fn un_yape_validado_cuenta_como_cualquier_pago_aprobado() {
    // Aceptación: 020-V5
    assert_eq!(excepcion(&[yape_validado(1, 28_000)]), None);
    assert!(matches!(
        excepcion(&[yape_validado(1, 25_000)]),
        Some(Excepcion::MontoDistinto { .. })
    ));
    assert!(matches!(
        excepcion(&[pasarela(1, 28_000), yape_validado(2, 28_000)]),
        Some(Excepcion::Duplicado { .. })
    ));
}

#[test]
fn un_pedido_anulado_con_dinero_cobrado_es_excepcion_hasta_que_se_pide_devolverlo() {
    // Aceptación: 020-V13
    use crate::{Moneda, PagoNeto, excepcion_de_anulado};
    let neto = |id: u128, monto: i64, registrado: i64| PagoNeto {
        id: uuid::Uuid::from_u128(id),
        monto: pen(monto),
        registrado: pen(registrado),
    };
    assert_eq!(
        excepcion_de_anulado(Moneda::Pen, &[]).unwrap(),
        None,
        "sin pagos no hay nada que devolver"
    );
    assert_eq!(
        excepcion_de_anulado(Moneda::Pen, &[neto(1, 14_000, 0), neto(2, 5_000, 0)]).unwrap(),
        Some(Excepcion::PedidoAnulado { pagado: pen(19_000) })
    );
    assert_eq!(
        excepcion_de_anulado(Moneda::Pen, &[neto(1, 14_000, 4_000)]).unwrap(),
        Some(Excepcion::PedidoAnulado { pagado: pen(10_000) }),
        "lo ya pedido devolver no cuenta"
    );
    assert_eq!(
        excepcion_de_anulado(Moneda::Pen, &[neto(1, 14_000, 14_000)]).unwrap(),
        None,
        "devolución registrada por todo: la alerta se apaga"
    );
}
