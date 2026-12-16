//! Estado del cobro (020-V3) y etapa de cobranza (020-V4). Frontend: pruebas «estado: pagado, 50 % (parcial), pendiente y
//! vencido…» y «cobranza por etapa» de `scripts/probar-pagos.mjs`.

use super::{PRECIO, cobro, hoy, lima, limite_pasado, limite_vigente, pasarela, pen, yape_validado};
use crate::{Cobro, EstadoCobro, EtapaCobranza, Separacion, Via};

fn estado(pagos: &[crate::Pago], limite: Option<time::OffsetDateTime>) -> EstadoCobro {
    cobro(pagos, limite).estado(hoy())
}

#[test]
fn estado_con_los_casos_del_frontend() {
    // Aceptación: 020-V3
    assert_eq!(
        estado(&[pasarela(1, 28_000)], limite_vigente()),
        EstadoCobro::Pagado
    );
    assert_eq!(
        estado(&[pasarela(1, 14_000)], limite_vigente()),
        EstadoCobro::Parcial
    );
    assert_eq!(estado(&[], limite_vigente()), EstadoCobro::Pendiente);
    assert_eq!(estado(&[], limite_pasado()), EstadoCobro::Vencido);
    let separo = estado(&[pasarela(1, 14_000)], limite_pasado());
    assert_eq!(
        separo,
        EstadoCobro::Parcial,
        "quien separó con 50 % no vence: debe el saldo"
    );
    let sin_validar = estado(&[super::pago(1, Via::Yape, 28_000)], limite_vigente());
    assert_eq!(
        sin_validar,
        EstadoCobro::Pendiente,
        "una captura sin validar no cuenta"
    );
    assert_eq!(
        estado(&[yape_validado(1, 28_000)], limite_vigente()),
        EstadoCobro::Pagado
    );
}

#[test]
fn borde_justo_en_la_separacion() {
    // Aceptación: 020-V3
    assert_eq!(
        estado(&[pasarela(1, 13_999)], limite_pasado()),
        EstadoCobro::Vencido,
        "un céntimo menos: no separó"
    );
    assert_eq!(
        estado(&[pasarela(1, 14_000)], limite_pasado()),
        EstadoCobro::Parcial,
        "justo la separación"
    );
    assert_eq!(
        estado(&[pasarela(1, 14_001)], limite_pasado()),
        EstadoCobro::Parcial
    );
    assert_eq!(
        estado(&[pasarela(1, 27_999)], limite_pasado()),
        EstadoCobro::Parcial
    );
    assert_eq!(
        estado(&[pasarela(1, 28_000)], limite_pasado()),
        EstadoCobro::Pagado,
        "justo el total, aunque haya vencido"
    );
}

#[test]
fn borde_justo_en_la_fecha_limite() {
    // Aceptación: 020-V3
    let limite = lima(2026, 12, 7, 12, 0);
    let c = cobro(&[], Some(limite));
    assert_eq!(
        c.estado(limite),
        EstadoCobro::Pendiente,
        "en el límite aún no vence"
    );
    assert_eq!(
        c.estado(limite + time::Duration::seconds(1)),
        EstadoCobro::Vencido,
        "un segundo después, vencido"
    );
    assert_eq!(
        c.estado(limite - time::Duration::seconds(1)),
        EstadoCobro::Pendiente
    );
}

#[test]
fn sin_fecha_limite_nunca_vence() {
    // Aceptación: 020-V3
    let c = cobro(&[], None);
    assert_eq!(c.estado(lima(2099, 1, 1, 0, 0)), EstadoCobro::Pendiente);
}

#[test]
fn la_separacion_sale_del_evento_y_no_es_siempre_la_mitad() {
    // Aceptación: 020-V3
    fn al_75(pagos: &[crate::Pago]) -> EstadoCobro {
        let c = Cobro::calcular(
            pen(PRECIO),
            pagos,
            &[],
            Separacion::nueva(75).unwrap(),
            limite_pasado(),
        )
        .unwrap();
        c.estado(hoy())
    }
    assert_eq!(
        al_75(&[pasarela(1, 14_000)]),
        EstadoCobro::Vencido,
        "50 % no alcanza al 75 %"
    );
    assert_eq!(al_75(&[pasarela(1, 21_000)]), EstadoCobro::Parcial);
}

#[test]
fn con_separacion_cero_no_pagar_nada_no_separa() {
    // Aceptación: 020-V3
    let c = Cobro::calcular(
        pen(PRECIO),
        &[],
        &[],
        Separacion::nueva(0).unwrap(),
        limite_pasado(),
    )
    .unwrap();
    assert!(!c.alcanza_separacion());
    assert_eq!(c.estado(hoy()), EstadoCobro::Vencido);
}

#[test]
fn con_separacion_cien_solo_el_total_es_parcial_o_mas() {
    // Aceptación: 020-V3
    let c = Cobro::calcular(
        pen(PRECIO),
        &[pasarela(1, 27_999)],
        &[],
        Separacion::nueva(100).unwrap(),
        limite_pasado(),
    )
    .unwrap();
    assert_eq!(c.estado(hoy()), EstadoCobro::Vencido);
}

#[test]
fn un_pedido_de_cero_esta_pagado() {
    // Aceptación: 020-V3
    let gratis = Cobro::calcular(pen(0), &[], &[], Separacion::nueva(50).unwrap(), limite_pasado()).unwrap();
    assert_eq!(gratis.estado(hoy()), EstadoCobro::Pagado);
}

#[test]
fn etapa_de_cobranza_con_los_casos_del_frontend() {
    // Aceptación: 020-V4
    let etapa = |pagos: &[crate::Pago], limite, enlace| cobro(pagos, limite).etapa(hoy(), enlace);
    assert_eq!(etapa(&[], limite_vigente(), false), EtapaCobranza::PorEnviar);
    assert_eq!(etapa(&[], limite_vigente(), true), EtapaCobranza::EnlaceEnviado);
    assert_eq!(
        etapa(&[pasarela(1, 14_000)], limite_vigente(), true),
        EtapaCobranza::Parcial
    );
    assert_eq!(etapa(&[], limite_pasado(), true), EtapaCobranza::Vencido);
    assert_eq!(
        etapa(&[pasarela(1, 28_000)], limite_vigente(), true),
        EtapaCobranza::Cobrado
    );
}

#[test]
fn la_etapa_no_depende_del_enlace_salvo_si_esta_pendiente() {
    // Aceptación: 020-V4
    let etapa = |pagos: &[crate::Pago], limite, enlace| cobro(pagos, limite).etapa(hoy(), enlace);
    for enlace in [false, true] {
        assert_eq!(
            etapa(&[pasarela(1, 14_000)], limite_pasado(), enlace),
            EtapaCobranza::Parcial
        );
        assert_eq!(etapa(&[], limite_pasado(), enlace), EtapaCobranza::Vencido);
        assert_eq!(
            etapa(&[pasarela(1, 28_000)], limite_pasado(), enlace),
            EtapaCobranza::Cobrado
        );
    }
}
