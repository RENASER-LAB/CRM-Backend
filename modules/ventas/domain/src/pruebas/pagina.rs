//! Qué encuentra la persona al abrir su enlace: cuánto toca pagar y cuándo ya no se puede. Precio S/ 280 y hoy 2026-12-07.

use super::{PRECIO, cobro, hoy, limite_pasado, limite_vigente, pen, yape_validado};
use crate::{CodigoDePago, ErrorVentas, EstadoPagina, EstadoPedido, PaginaDePago, Pago, SituacionDelEnlace};

/// Un enlace vigente por `monto` de un pedido abierto, sin pagos.
fn enlace(monto: i64) -> SituacionDelEnlace {
    SituacionDelEnlace {
        monto: pen(monto),
        pagado_por_enlace: pen(0),
        vence_en: limite_vigente(),
        pedido: EstadoPedido::Abierto,
        por_revisar: false,
    }
}

/// El estado de la página y los céntimos que cobra.
fn ver(s: SituacionDelEnlace, pagos: &[Pago]) -> (EstadoPagina, i64) {
    let p = PaginaDePago::calcular(s, &cobro(pagos, s.vence_en), hoy()).unwrap();
    (p.estado(), p.por_pagar().centimos())
}

#[test]
fn cobra_lo_que_dice_el_enlace_sin_pasar_del_saldo() {
    assert_eq!(ver(enlace(PRECIO), &[]), (EstadoPagina::PorPagar, 28_000));
    assert_eq!(ver(enlace(14_000), &[]), (EstadoPagina::PorPagar, 14_000));
    // La separación entró por otro lado: el enlace por el total cobra solo el resto.
    let separacion = [yape_validado(1, 14_000)];
    assert_eq!(ver(enlace(PRECIO), &separacion), (EstadoPagina::PorPagar, 14_000));
}

#[test]
fn un_enlace_de_separacion_ya_pagado_no_vuelve_a_cobrar() {
    let s = SituacionDelEnlace {
        pagado_por_enlace: pen(5_000),
        ..enlace(5_000)
    };
    assert_eq!(ver(s, &[yape_validado(1, 5_000)]), (EstadoPagina::Pagado, 0));
    // Si por el enlace entró menos, cobra la diferencia.
    let s = SituacionDelEnlace {
        pagado_por_enlace: pen(3_000),
        ..enlace(5_000)
    };
    assert_eq!(
        ver(s, &[yape_validado(1, 3_000)]),
        (EstadoPagina::PorPagar, 2_000)
    );
}

#[test]
fn no_se_paga_dos_veces_ni_vencido_ni_anulado() {
    let pagado = [yape_validado(1, PRECIO)];
    assert_eq!(ver(enlace(PRECIO), &pagado), (EstadoPagina::Pagado, 0));
    let revision = SituacionDelEnlace {
        por_revisar: true,
        ..enlace(PRECIO)
    };
    assert_eq!(ver(revision, &[]), (EstadoPagina::EnRevision, 0));
    let vencido = SituacionDelEnlace {
        vence_en: limite_pasado(),
        ..enlace(PRECIO)
    };
    assert_eq!(ver(vencido, &[]), (EstadoPagina::Vencido, 0));
    let anulado = SituacionDelEnlace {
        pedido: EstadoPedido::Anulado,
        ..vencido
    };
    assert_eq!(ver(anulado, &pagado), (EstadoPagina::Anulado, 0));
}

#[test]
fn a_quien_ya_pago_no_se_le_dice_que_vencio() {
    let vencido = SituacionDelEnlace {
        vence_en: limite_pasado(),
        ..enlace(PRECIO)
    };
    assert_eq!(ver(vencido, &[yape_validado(1, PRECIO)]).0, EstadoPagina::Pagado);
    let revision = SituacionDelEnlace {
        por_revisar: true,
        ..vencido
    };
    assert_eq!(ver(revision, &[]).0, EstadoPagina::EnRevision);
}

#[test]
fn justo_en_el_limite_aun_se_paga_y_sin_limite_no_vence() {
    let en_punto = SituacionDelEnlace {
        vence_en: Some(hoy()),
        ..enlace(PRECIO)
    };
    assert_eq!(ver(en_punto, &[]).0, EstadoPagina::PorPagar);
    let sin_limite = SituacionDelEnlace {
        vence_en: None,
        ..enlace(PRECIO)
    };
    assert_eq!(ver(sin_limite, &[]).0, EstadoPagina::PorPagar);
}

#[test]
fn solo_la_pagina_por_pagar_deja_subir_una_captura() {
    let exigir = |s| {
        PaginaDePago::calcular(s, &cobro(&[], s.vence_en), hoy())
            .unwrap()
            .exigir_por_pagar()
    };
    assert_eq!(exigir(enlace(PRECIO)), Ok(()));
    let revision = SituacionDelEnlace {
        por_revisar: true,
        ..enlace(PRECIO)
    };
    assert_eq!(
        exigir(revision),
        Err(ErrorVentas::dato("enlace", "ya tiene una captura en revisión"))
    );
    let pagado = SituacionDelEnlace {
        pagado_por_enlace: pen(PRECIO),
        ..enlace(PRECIO)
    };
    assert_eq!(exigir(pagado), Err(ErrorVentas::dato("enlace", "ya está pagado")));
    let anulado = SituacionDelEnlace {
        pedido: EstadoPedido::Anulado,
        ..enlace(PRECIO)
    };
    assert_eq!(
        exigir(anulado),
        Err(ErrorVentas::dato("enlace", "es de un pedido anulado"))
    );
}

#[test]
fn una_devolucion_no_vuelve_a_cobrar_con_el_mismo_enlace() {
    // Pagó los S/ 280 por el enlace y se le devolvieron S/ 100: hay saldo, pero cobrarlo pide otro enlace.
    let s = SituacionDelEnlace {
        pagado_por_enlace: pen(PRECIO),
        ..enlace(PRECIO)
    };
    assert_eq!(ver(s, &[yape_validado(1, 18_000)]), (EstadoPagina::Pagado, 0));
}

#[test]
fn el_codigo_tiene_una_sola_forma_y_no_sale_en_las_trazas() {
    let bueno = "0123456789abcdef".repeat(4);
    let codigo = CodigoDePago::desde_texto(&bueno).unwrap();
    assert_eq!(codigo.como_texto(), bueno);
    assert!(!format!("{codigo:?}").contains("0123"));
    for malo in [
        "",
        &bueno[1..],
        &format!("{bueno}0"),
        &bueno.to_uppercase(),
        &"g".repeat(64),
    ] {
        assert!(CodigoDePago::desde_texto(malo).is_none(), "{malo}");
    }
}

#[test]
fn con_la_separacion_pagada_el_saldo_se_paga_aunque_pase_el_limite() {
    // Aceptación: 029-R9 (dueño, 2026-12-21)
    let confirmado = SituacionDelEnlace {
        vence_en: limite_pasado(),
        pedido: EstadoPedido::Confirmado,
        ..enlace(PRECIO)
    };
    assert_eq!(
        ver(confirmado, &[yape_validado(1, 14_000)]),
        (EstadoPagina::PorPagar, 14_000)
    );
    let abierto = SituacionDelEnlace {
        pedido: EstadoPedido::Abierto,
        ..confirmado
    };
    assert_eq!(ver(abierto, &[yape_validado(1, 10_000)]).0, EstadoPagina::Vencido);
}
