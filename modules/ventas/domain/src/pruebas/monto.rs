//! El dinero: aritmética comprobada, una sola moneda por operación y el rango de `numeric(12,2)`. Sin equivalente en el frontend
//! (usa `number`): aquí es la base de 020-V1 y 020-V2.

use super::pen;
use crate::{ErrorVentas, MAX_CENTIMOS, Moneda, Monto};

#[test]
fn moneda_solo_pen_o_usd() {
    // Aceptación: 020-V1
    assert_eq!(Moneda::desde_texto("PEN").unwrap(), Moneda::Pen);
    assert_eq!(Moneda::desde_texto("USD").unwrap(), Moneda::Usd);
    for malo in ["EUR", "pen", "", "PEN "] {
        assert_eq!(
            Moneda::desde_texto(malo).unwrap_err(),
            ErrorVentas::dato("moneda", "debe ser PEN o USD"),
            "{malo:?}"
        );
    }
}

#[test]
fn monto_negativo_o_mayor_que_numeric_no_se_construye() {
    // Aceptación: 020-V1
    assert!(Monto::nuevo(0, Moneda::Pen).is_ok());
    assert!(Monto::nuevo(MAX_CENTIMOS, Moneda::Pen).is_ok());
    assert_eq!(Monto::nuevo(-1, Moneda::Pen), Err(ErrorVentas::MontoFueraDeRango));
    assert_eq!(
        Monto::nuevo(MAX_CENTIMOS + 1, Moneda::Pen),
        Err(ErrorVentas::MontoFueraDeRango)
    );
}

#[test]
fn sumar_y_restar_son_comprobados() {
    // Aceptación: 020-V1
    assert_eq!(pen(100).sumar(pen(250)).unwrap(), pen(350));
    assert_eq!(pen(350).restar(pen(250)).unwrap(), pen(100));
    assert_eq!(
        pen(100).restar(pen(101)),
        Err(ErrorVentas::MontoFueraDeRango),
        "no queda negativo"
    );
    assert_eq!(
        pen(MAX_CENTIMOS).sumar(pen(1)),
        Err(ErrorVentas::MontoFueraDeRango),
        "no cabe en numeric(12,2)"
    );
}

#[test]
fn mezclar_monedas_es_un_error() {
    // Aceptación: 020-V1
    let dolares = Monto::nuevo(100, Moneda::Usd).unwrap();
    let error = ErrorVentas::MonedaDistinta {
        izquierda: "PEN",
        derecha: "USD",
    };
    assert_eq!(pen(100).sumar(dolares), Err(error.clone()));
    assert_eq!(pen(100).restar(dolares), Err(error.clone()));
    assert_eq!(pen(100).restar_hasta_cero(dolares), Err(error.clone()));
    assert_eq!(pen(100).comparar(dolares), Err(error));
}

#[test]
fn restar_hasta_cero_nunca_deja_negativo() {
    // Aceptación: 020-V2
    assert_eq!(pen(100).restar_hasta_cero(pen(300)).unwrap(), pen(0));
    assert_eq!(pen(300).restar_hasta_cero(pen(100)).unwrap(), pen(200));
    assert_eq!(
        pen(100).restar_hasta_cero(pen(100)).unwrap(),
        pen(0),
        "borde: justo igual"
    );
}

#[test]
fn por_cantidad_no_desborda_en_silencio() {
    // Aceptación: 020-V1
    assert_eq!(pen(9_000).por_cantidad(3).unwrap(), pen(27_000));
    assert_eq!(
        pen(MAX_CENTIMOS).por_cantidad(2),
        Err(ErrorVentas::MontoFueraDeRango)
    );
    assert_eq!(
        pen(MAX_CENTIMOS).por_cantidad(u32::MAX),
        Err(ErrorVentas::MontoFueraDeRango),
        "ni siquiera en i64"
    );
}

#[test]
fn porcentaje_redondea_hacia_arriba() {
    // Aceptación: 020-V3
    assert_eq!(pen(28_000).porcentaje_hacia_arriba(50).unwrap(), pen(14_000));
    assert_eq!(
        pen(10_001).porcentaje_hacia_arriba(50).unwrap(),
        pen(5_001),
        "5000,5 sube al céntimo"
    );
    assert_eq!(pen(1).porcentaje_hacia_arriba(1).unwrap(), pen(1));
    assert_eq!(pen(28_000).porcentaje_hacia_arriba(0).unwrap(), pen(0));
    assert_eq!(pen(28_000).porcentaje_hacia_arriba(100).unwrap(), pen(28_000));
}

#[test]
fn texto_de_un_monto_va_y_viene_con_dos_decimales() {
    // Aceptación: 020-V1
    for (texto, centimos) in [
        ("280", 28_000),
        ("280.5", 28_050),
        ("280.50", 28_050),
        ("0.05", 5),
        ("0", 0),
    ] {
        assert_eq!(
            Monto::desde_texto(texto, Moneda::Pen).unwrap(),
            pen(centimos),
            "{texto}"
        );
    }
    assert_eq!(pen(28_050).como_texto(), "280.50");
    assert_eq!(pen(5).como_texto(), "0.05");
    for malo in [
        "",
        "-1",
        "1.234",
        "1.",
        ".5",
        "1,5",
        "abc",
        "1e3",
        " 1",
        "99999999999999999999",
    ] {
        assert!(Monto::desde_texto(malo, Moneda::Pen).is_err(), "{malo:?}");
    }
    assert_eq!(
        Monto::desde_texto("10000000000.00", Moneda::Pen),
        Err(ErrorVentas::MontoFueraDeRango)
    );
}
