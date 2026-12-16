//! Transiciones (020-V6): pedido abierto → confirmado → anulado y pago por revisar → aprobado | rechazado. Frontend:
//! «validar Yape» y «rechazar» de la prueba «acciones» (`revisarYape`); el pedido y sus estados salen de la decisión 7.

use super::{hoy, lima, pen, persona};
use crate::{ErrorVentas, EstadoPago, EstadoPedido, ItemPedido, Moneda, Pago, Pedido, Via};
use uuid::Uuid;

fn pedido() -> Pedido {
    let item = ItemPedido::nuevo(Uuid::from_u128(1), 1, pen(28_000), pen(0)).unwrap();
    Pedido::nuevo(Moneda::Pen, vec![item]).unwrap()
}

fn captura() -> Pago {
    Pago::recibir(Uuid::from_u128(7), Via::Yape, pen(28_000), hoy())
}

fn invalida(de: &'static str, a: &'static str) -> Result<(), ErrorVentas> {
    Err(ErrorVentas::TransicionInvalida { de, a })
}

#[test]
fn el_pedido_nace_abierto_y_va_a_confirmado_y_a_anulado() {
    // Aceptación: 020-V6
    let mut p = pedido();
    assert_eq!(p.estado(), EstadoPedido::Abierto);
    assert_eq!(p.confirmar(), Ok(()));
    assert_eq!(p.estado(), EstadoPedido::Confirmado);
    assert_eq!(p.anular(), Ok(()));
    assert_eq!(p.estado(), EstadoPedido::Anulado);
}

#[test]
fn un_pedido_abierto_sin_pagos_tambien_se_anula() {
    // Aceptación: 020-V6
    let mut p = pedido();
    assert_eq!(p.anular(), Ok(()));
    assert_eq!(p.estado(), EstadoPedido::Anulado);
    assert_eq!(
        p.confirmar(),
        invalida("anulado", "confirmado"),
        "un anulado no se confirma"
    );
    assert_eq!(p.anular(), invalida("anulado", "anulado"));
}

#[test]
fn cualquier_otra_transicion_del_pedido_falla_y_no_cambia_el_estado() {
    // Aceptación: 020-V6
    let mut confirmado = pedido();
    confirmado.confirmar().unwrap();
    assert_eq!(confirmado.confirmar(), invalida("confirmado", "confirmado"));
    assert_eq!(confirmado.estado(), EstadoPedido::Confirmado);

    let mut anulado = pedido();
    anulado.confirmar().unwrap();
    anulado.anular().unwrap();
    assert_eq!(
        anulado.confirmar(),
        invalida("anulado", "confirmado"),
        "anulado no vuelve"
    );
    assert_eq!(anulado.anular(), invalida("anulado", "anulado"));
    assert_eq!(anulado.estado(), EstadoPedido::Anulado);
}

#[test]
fn el_pedido_guardado_sigue_desde_su_estado() {
    // Aceptación: 020-V6
    let items = pedido().items().to_vec();
    let mut p = Pedido::desde_guardado(Moneda::Pen, EstadoPedido::Confirmado, items).unwrap();
    assert_eq!(p.confirmar(), invalida("confirmado", "confirmado"));
    assert_eq!(p.anular(), Ok(()));
    for e in [
        EstadoPedido::Abierto,
        EstadoPedido::Confirmado,
        EstadoPedido::Anulado,
    ] {
        assert_eq!(EstadoPedido::desde_texto(e.como_texto()), Ok(e));
    }
    assert!(EstadoPedido::desde_texto("cobrado").is_err());
}

#[test]
fn una_captura_nace_por_revisar_y_se_aprueba_con_quien_y_cuando() {
    // Aceptación: 020-V6
    let mut p = captura();
    assert_eq!(p.estado(), EstadoPago::PorRevisar);
    assert_eq!((p.revisado_por(), p.revisado_en()), (None, None));
    let cuando = lima(2026, 12, 7, 15, 30);
    assert_eq!(p.aprobar(persona(5), cuando), Ok(()));
    assert_eq!(p.estado(), EstadoPago::Aprobado);
    assert_eq!(
        (p.revisado_por(), p.revisado_en()),
        (Some(persona(5)), Some(cuando))
    );
}

#[test]
fn una_captura_se_rechaza_y_ya_no_cuenta() {
    // Aceptación: 020-V6
    let mut p = captura();
    assert_eq!(p.rechazar(persona(5), hoy()), Ok(()));
    assert_eq!(p.estado(), EstadoPago::Rechazado);
    assert!(!p.cuenta());
}

#[test]
fn un_pago_ya_revisado_no_se_revisa_otra_vez() {
    // Aceptación: 020-V6
    let mut aprobado = captura();
    aprobado.aprobar(persona(5), hoy()).unwrap();
    assert_eq!(
        aprobado.rechazar(persona(6), hoy()),
        invalida("aprobado", "rechazado")
    );
    assert_eq!(
        aprobado.aprobar(persona(6), hoy()),
        invalida("aprobado", "aprobado")
    );
    assert_eq!(
        aprobado.revisado_por(),
        Some(persona(5)),
        "no cambia quién lo revisó primero"
    );

    let mut rechazado = captura();
    rechazado.rechazar(persona(5), hoy()).unwrap();
    assert_eq!(
        rechazado.aprobar(persona(6), hoy()),
        invalida("rechazado", "aprobado")
    );
    assert_eq!(rechazado.estado(), EstadoPago::Rechazado);
}

#[test]
fn un_pago_de_pasarela_nace_aprobado_y_no_se_revisa() {
    // Aceptación: 020-V6
    let mut p = Pago::recibir(Uuid::from_u128(8), Via::Niubiz, pen(28_000), hoy());
    assert_eq!(p.estado(), EstadoPago::Aprobado);
    assert!(p.cuenta());
    assert_eq!(p.rechazar(persona(1), hoy()), invalida("aprobado", "rechazado"));
    assert_eq!(
        Pago::recibir(Uuid::from_u128(9), Via::Hotmart, pen(1), hoy()).estado(),
        EstadoPago::Aprobado
    );
    assert_eq!(
        Pago::recibir(Uuid::from_u128(9), Via::Transferencia, pen(1), hoy()).estado(),
        EstadoPago::PorRevisar
    );
}

#[test]
fn los_textos_de_via_y_estado_van_y_vienen() {
    // Aceptación: 020-V6
    for v in [Via::Niubiz, Via::Hotmart, Via::Yape, Via::Transferencia] {
        assert_eq!(Via::desde_texto(v.como_texto()), Ok(v));
    }
    for e in [
        EstadoPago::PorRevisar,
        EstadoPago::Aprobado,
        EstadoPago::Rechazado,
    ] {
        assert_eq!(EstadoPago::desde_texto(e.como_texto()), Ok(e));
    }
    assert!(Via::desde_texto("paypal").is_err());
    assert!(EstadoPago::desde_texto("pendiente").is_err());
}
