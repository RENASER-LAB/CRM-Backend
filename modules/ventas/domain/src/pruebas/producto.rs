//! El producto, su estado y el enlace de pago manual (lo nuevo de T3 en el dominio).

use super::{pen, persona};
use crate::{EnlacePago, ErrorVentas, EstadoProducto, Moneda, Monto, Producto, TipoProducto};
use kernel::MarcaId;
use uuid::Uuid;

fn producto() -> Producto {
    let marca = MarcaId::desde(Uuid::from_u128(5));
    Producto::nuevo(
        "  Retiro de diciembre ",
        TipoProducto::Evento,
        pen(28_000),
        marca,
        Some(persona(1)),
    )
    .unwrap()
}

#[test]
fn un_producto_nace_en_borrador_con_el_nombre_limpio() {
    let p = producto();
    assert_eq!(
        (p.nombre(), p.estado(), p.tipo()),
        (
            "Retiro de diciembre",
            EstadoProducto::Borrador,
            TipoProducto::Evento
        )
    );
    assert_eq!(p.precio(), pen(28_000));
}

#[test]
fn el_nombre_es_obligatorio_y_acotado() {
    let marca = MarcaId::desde(Uuid::from_u128(5));
    let nuevo = |n: &str| Producto::nuevo(n, TipoProducto::Curso, pen(0), marca, None);
    assert!(nuevo("").is_err() && nuevo("   ").is_err());
    assert!(nuevo(&"a".repeat(crate::MAX_NOMBRE + 1)).is_err());
    assert!(
        nuevo(&"a".repeat(crate::MAX_NOMBRE)).is_ok(),
        "borde: 200 caracteres"
    );
    assert!(producto().renombrar("").is_err());
}

#[test]
fn el_estado_avanza_borrador_a_la_venta_cerrado_y_nada_mas() {
    // Aceptación: 020-V6
    let mut p = producto();
    assert_eq!(
        p.pasar_a(EstadoProducto::Cerrado),
        Err(ErrorVentas::TransicionInvalida {
            de: "borrador",
            a: "cerrado"
        })
    );
    assert_eq!(p.pasar_a(EstadoProducto::ALaVenta), Ok(()));
    assert_eq!(
        p.pasar_a(EstadoProducto::Borrador),
        Err(ErrorVentas::TransicionInvalida {
            de: "a_la_venta",
            a: "borrador"
        })
    );
    assert_eq!(
        p.pasar_a(EstadoProducto::ALaVenta),
        Err(ErrorVentas::TransicionInvalida {
            de: "a_la_venta",
            a: "a_la_venta"
        })
    );
    assert_eq!(p.pasar_a(EstadoProducto::Cerrado), Ok(()));
    assert_eq!(
        p.pasar_a(EstadoProducto::ALaVenta),
        Err(ErrorVentas::TransicionInvalida {
            de: "cerrado",
            a: "a_la_venta"
        })
    );
}

#[test]
fn el_precio_no_cambia_de_moneda_ni_en_un_producto_cerrado() {
    let mut p = producto();
    assert_eq!(p.cambiar_precio(pen(30_000)), Ok(()));
    let dolares = Monto::nuevo(100, Moneda::Usd).unwrap();
    assert_eq!(
        p.cambiar_precio(dolares),
        Err(ErrorVentas::MonedaDistinta {
            izquierda: "PEN",
            derecha: "USD"
        })
    );
    p.pasar_a(EstadoProducto::ALaVenta).unwrap();
    p.pasar_a(EstadoProducto::Cerrado).unwrap();
    assert!(p.cambiar_precio(pen(1)).is_err());
}

#[test]
fn los_textos_de_tipo_y_estado_van_y_vienen() {
    for t in [
        TipoProducto::Evento,
        TipoProducto::Curso,
        TipoProducto::Servicio,
        TipoProducto::ContenidoDigital,
    ] {
        assert_eq!(TipoProducto::desde_texto(t.como_texto()), Ok(t));
    }
    for e in [
        EstadoProducto::Borrador,
        EstadoProducto::ALaVenta,
        EstadoProducto::Cerrado,
    ] {
        assert_eq!(EstadoProducto::desde_texto(e.como_texto()), Ok(e));
    }
    assert!(TipoProducto::desde_texto("otro").is_err() && EstadoProducto::desde_texto("otro").is_err());
}

#[test]
fn el_enlace_pide_monto_mayor_que_cero_sin_pasar_del_total_y_una_url_http() {
    let total = pen(28_000);
    assert!(
        EnlacePago::nuevo(pen(28_000), total, "https://pago.example/abc").is_ok(),
        "borde: el total"
    );
    assert!(EnlacePago::nuevo(pen(1), total, "http://pago.example/abc").is_ok());
    assert!(EnlacePago::nuevo(pen(0), total, "https://x.example").is_err());
    assert!(EnlacePago::nuevo(pen(28_001), total, "https://x.example").is_err());
    for mala in [
        "",
        "ftp://x.example",
        "https://x .example",
        "javascript:alert(1)",
        "https://x.example/a\nb",
    ] {
        assert!(EnlacePago::nuevo(pen(100), total, mala).is_err(), "{mala:?}");
    }
    let larga = format!("https://x.example/{}", "a".repeat(crate::MAX_URL));
    assert!(EnlacePago::nuevo(pen(100), total, &larga).is_err());
}

#[test]
fn el_cobro_de_cifras_calcula_estado_y_saldo_sin_cargar_los_pagos() {
    use crate::{Cobro, EstadoCobro, Separacion};
    let sep = Separacion::nueva(50).unwrap();
    let hoy = super::hoy();
    let al_dia = Cobro::de_cifras(pen(28_000), pen(14_000), sep, super::limite_pasado()).unwrap();
    assert_eq!(
        (al_dia.saldo(), al_dia.estado(hoy)),
        (pen(14_000), EstadoCobro::Parcial)
    );
    let vencido = Cobro::de_cifras(pen(28_000), pen(100), sep, super::limite_pasado()).unwrap();
    assert_eq!(vencido.estado(hoy), EstadoCobro::Vencido);
    assert_eq!(vencido.excepcion(), None);
    let dolares = Monto::nuevo(1, Moneda::Usd).unwrap();
    assert!(Cobro::de_cifras(pen(28_000), dolares, sep, None).is_err());
}
