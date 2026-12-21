//! Con qué cobra una marca: datos válidos, medios con sus datos y solo los que sirven en la moneda del pedido.

use crate::{CuentaBancaria, CuentaYape, DatosDeCobro, ErrorVentas, MAX_CUENTAS, MedioCobro, Moneda, Via};

fn yape() -> CuentaYape {
    CuentaYape::nueva(" 987 654 321 ", " Escuela Renaser ", None).unwrap()
}

fn cuenta(moneda: Moneda) -> CuentaBancaria {
    CuentaBancaria::nueva(
        "BCP",
        moneda,
        "191-1234567-0-12",
        Some("002 191 001234567012 55"),
        "Renaser",
    )
    .unwrap()
}

/// El campo que el dominio rechazó.
fn campo<T: std::fmt::Debug>(r: Result<T, ErrorVentas>) -> &'static str {
    match r.unwrap_err() {
        ErrorVentas::Dato { campo, .. } => campo,
        otro => panic!("se esperaba un dato inválido: {otro}"),
    }
}

#[test]
fn los_datos_se_guardan_limpios() {
    assert_eq!(
        (yape().celular(), yape().titular()),
        ("987654321", "Escuela Renaser")
    );
    let c = cuenta(Moneda::Pen);
    assert_eq!(c.numero(), "1911234567012");
    assert_eq!(c.interbancario(), Some("00219100123456701255"));
    let sin = CuentaBancaria::nueva("BCP", Moneda::Pen, "1911234567", Some("  "), "Renaser").unwrap();
    assert_eq!(sin.interbancario(), None);
}

#[test]
fn un_dato_mal_escrito_no_se_puede_construir() {
    for malo in [
        "",
        "98765432",
        "9876543210",
        "887654321",
        "98765432a",
        "+51987654321",
    ] {
        assert_eq!(
            campo(CuentaYape::nueva(malo, "Renaser", None)),
            "celular",
            "{malo}"
        );
    }
    assert_eq!(campo(CuentaYape::nueva("987654321", "  ", None)), "titular");
    assert_eq!(campo(CuentaYape::nueva("987654321", "a\nb", None)), "titular");
    let largo = "a".repeat(121);
    assert_eq!(campo(CuentaYape::nueva("987654321", &largo, None)), "titular");
    for malo in ["12345", "<script>", "123456ñ", &"1".repeat(35)] {
        let r = CuentaBancaria::nueva("BCP", Moneda::Pen, malo, None, "Renaser");
        assert_eq!(campo(r), "numero", "{malo}");
    }
    let r = CuentaBancaria::nueva("BCP", Moneda::Pen, "1911234567", Some("1"), "Renaser");
    assert_eq!(campo(r), "interbancario");
}

#[test]
fn no_se_ofrece_un_medio_sin_sus_datos_ni_repetido() {
    use MedioCobro::{Transferencia, Yape};
    assert_eq!(campo(DatosDeCobro::nuevos(None, vec![], vec![Yape])), "medios");
    assert_eq!(
        campo(DatosDeCobro::nuevos(Some(yape()), vec![], vec![Transferencia])),
        "medios"
    );
    assert_eq!(
        campo(DatosDeCobro::nuevos(Some(yape()), vec![], vec![Yape, Yape])),
        "medios"
    );
    let muchas = vec![cuenta(Moneda::Pen); MAX_CUENTAS + 1];
    assert_eq!(campo(DatosDeCobro::nuevos(None, muchas, vec![])), "cuentas");
    let guardado = DatosDeCobro::nuevos(Some(yape()), vec![], vec![]).unwrap();
    assert!(guardado.yape().is_some() && guardado.medios_en(Moneda::Pen).is_empty());
}

#[test]
fn solo_se_muestran_los_medios_que_sirven_en_la_moneda() {
    use MedioCobro::{Transferencia, Yape};
    let d = DatosDeCobro::nuevos(Some(yape()), vec![cuenta(Moneda::Pen)], vec![Transferencia, Yape]).unwrap();
    assert_eq!(d.medios_en(Moneda::Pen), [Transferencia, Yape]);
    assert!(d.medios_en(Moneda::Usd).is_empty());
    let d = DatosDeCobro::nuevos(Some(yape()), vec![cuenta(Moneda::Usd)], vec![Yape, Transferencia]).unwrap();
    assert_eq!(d.medios_en(Moneda::Pen), [Yape]);
    assert_eq!(d.medios_en(Moneda::Usd), [Transferencia]);
    assert_eq!(d.cuentas_en(Moneda::Pen).count(), 0);
}

#[test]
fn un_medio_es_la_via_con_que_se_registra_su_pago() {
    assert_eq!(MedioCobro::desde_texto("yape").unwrap().via(), Via::Yape);
    assert_eq!(
        MedioCobro::desde_texto("transferencia").unwrap().via(),
        Via::Transferencia
    );
    for pasarela in ["niubiz", "hotmart", "Yape", ""] {
        assert_eq!(campo(MedioCobro::desde_texto(pasarela)), "medio");
    }
}
