//! El reembolso (020-V7). Frontend: `devolverPago` de la prueba «acciones» (devolver el pago repetido resuelve la excepción);
//! aquí el reembolso es un registro aparte y el pago queda aprobado (ver las preguntas al dueño en el informe de T1).

use super::{hoy, lima, pago, pasarela, pen, persona, yape_rechazado, yape_validado};
use crate::{ErrorVentas, Reembolso, Via};

fn pedir(pagado: &crate::Pago, anteriores: &[i64], centimos: i64) -> Result<Reembolso, ErrorVentas> {
    let anteriores: Vec<_> = anteriores.iter().map(|c| pen(*c)).collect();
    Reembolso::solicitar(pagado, &anteriores, pen(centimos), "Pagó dos veces", persona(1))
}

#[test]
fn un_reembolso_valido_nace_sin_aprobar() {
    // Aceptación: 020-V7
    let r = pedir(&pasarela(2, 28_000), &[], 28_000).unwrap();
    assert_eq!(r.pago(), uuid::Uuid::from_u128(2));
    assert_eq!(r.monto(), pen(28_000));
    assert_eq!(r.motivo(), "Pagó dos veces");
    assert_eq!(r.solicitado_por(), persona(1));
    assert_eq!(r.aprobado(), None);
}

#[test]
fn el_monto_debe_ser_mayor_que_cero() {
    // Aceptación: 020-V7
    let sin_monto = pedir(&pasarela(2, 28_000), &[], 0);
    assert_eq!(sin_monto, Err(ErrorVentas::dato("monto", "debe ser mayor que 0")));
}

#[test]
fn el_motivo_es_obligatorio_y_acotado() {
    // Aceptación: 020-V7
    let p = pasarela(2, 28_000);
    for motivo in ["", "   "] {
        let r = Reembolso::solicitar(&p, &[], pen(100), motivo, persona(1));
        assert_eq!(
            r,
            Err(ErrorVentas::dato(
                "motivo",
                "es obligatorio y de hasta 500 caracteres"
            )),
            "{motivo:?}"
        );
    }
    let largo = "a".repeat(crate::MAX_MOTIVO + 1);
    assert!(Reembolso::solicitar(&p, &[], pen(100), &largo, persona(1)).is_err());
    let justo = "a".repeat(crate::MAX_MOTIVO);
    assert!(
        Reembolso::solicitar(&p, &[], pen(100), &justo, persona(1)).is_ok(),
        "borde: 500 caracteres"
    );
}

#[test]
fn la_suma_de_los_reembolsos_no_pasa_del_pago() {
    // Aceptación: 020-V7
    let p = pasarela(2, 28_000);
    assert!(pedir(&p, &[], 28_000).is_ok(), "borde: todo el pago");
    assert_eq!(
        pedir(&p, &[], 28_001).unwrap_err(),
        ErrorVentas::ReembolsoExcedido
    );
    assert!(
        pedir(&p, &[10_000, 8_000], 10_000).is_ok(),
        "borde: justo lo que queda"
    );
    assert_eq!(
        pedir(&p, &[10_000, 8_000], 10_001).unwrap_err(),
        ErrorVentas::ReembolsoExcedido
    );
    assert_eq!(
        pedir(&p, &[28_000], 1).unwrap_err(),
        ErrorVentas::ReembolsoExcedido,
        "ya se devolvió todo"
    );
}

#[test]
fn solo_se_reembolsa_un_pago_aprobado() {
    // Aceptación: 020-V7
    let por_revisar = pago(3, Via::Yape, 28_000);
    assert_eq!(
        pedir(&por_revisar, &[], 100).unwrap_err(),
        ErrorVentas::PagoNoAprobado
    );
    assert_eq!(
        pedir(&yape_rechazado(4, 28_000), &[], 100).unwrap_err(),
        ErrorVentas::PagoNoAprobado
    );
    assert!(pedir(&yape_validado(5, 28_000), &[], 100).is_ok());
}

#[test]
fn un_reembolso_en_otra_moneda_que_el_pago_es_un_error() {
    // Aceptación: 020-V7
    let dolares = crate::Monto::nuevo(100, crate::Moneda::Usd).unwrap();
    let r = Reembolso::solicitar(&pasarela(2, 28_000), &[], dolares, "x", persona(1));
    assert_eq!(
        r,
        Err(ErrorVentas::MonedaDistinta {
            izquierda: "USD",
            derecha: "PEN"
        })
    );
}

#[test]
fn se_aprueba_una_sola_vez() {
    // Aceptación: 020-V7
    let mut r = pedir(&pasarela(2, 28_000), &[], 28_000).unwrap();
    let primera = lima(2026, 12, 8, 9, 0);
    assert_eq!(r.aprobar(persona(9), primera), Ok(()));
    assert_eq!(r.aprobado(), Some((persona(9), primera)));
    assert_eq!(
        r.aprobar(persona(10), hoy()),
        Err(ErrorVentas::ReembolsoYaAprobado)
    );
    assert_eq!(
        r.aprobado(),
        Some((persona(9), primera)),
        "no cambia quién lo aprobó ni cuándo"
    );
}

#[test]
fn quien_lo_registro_no_puede_aprobarlo_ni_siendo_administrador() {
    // Aceptación: 020-V7
    let mut r = pedir(&pasarela(2, 28_000), &[], 28_000).unwrap();
    assert_eq!(
        r.aprobar(persona(1), hoy()),
        Err(ErrorVentas::AprobadorEsSolicitante)
    );
    assert_eq!(r.aprobado(), None, "sigue sin aprobar");
    assert_eq!(r.aprobar(persona(2), hoy()), Ok(()), "otra persona sí puede");
}

#[test]
fn un_reembolso_guardado_ya_aprobado_no_se_aprueba_otra_vez() {
    // Aceptación: 020-V7
    let aprobado = Some((persona(9), hoy()));
    let mut r = Reembolso::desde_guardado(
        uuid::Uuid::from_u128(2),
        pen(100),
        "x".into(),
        persona(1),
        aprobado,
        None,
    );
    assert_eq!(
        r.aprobar(persona(10), hoy()),
        Err(ErrorVentas::ReembolsoYaAprobado)
    );
}

#[test]
fn una_devolucion_pendiente_se_rechaza_una_vez_con_motivo_y_nunca_por_quien_la_registro() {
    // Aceptación: 020-V14
    let mut r = pedir(&pasarela(2, 28_000), &[], 14_000).unwrap();
    assert_eq!(
        r.rechazar(persona(1), hoy(), "No corresponde"),
        Err(ErrorVentas::AprobadorEsSolicitante),
        "quien la registró no la rechaza"
    );
    assert!(
        r.rechazar(persona(9), hoy(), "   ").is_err(),
        "sin motivo no se rechaza"
    );
    assert!(
        r.rechazar(persona(9), hoy(), &"x".repeat(crate::MAX_MOTIVO + 1))
            .is_err()
    );
    assert!(r.vigente());
    r.rechazar(persona(9), hoy(), "  No pagó dos veces  ").unwrap();
    assert!(!r.vigente(), "rechazada ya no reserva su monto");
    let rechazo = r.rechazado().unwrap();
    assert_eq!(
        (rechazo.por, rechazo.motivo.as_str()),
        (persona(9), "No pagó dos veces")
    );
    assert_eq!(
        r.rechazar(persona(9), hoy(), "otra vez"),
        Err(ErrorVentas::ReembolsoYaRechazado)
    );
    assert_eq!(
        r.aprobar(persona(9), hoy()),
        Err(ErrorVentas::ReembolsoYaRechazado),
        "rechazada no se aprueba"
    );
    let mut aprobada = pedir(&pasarela(2, 28_000), &[], 14_000).unwrap();
    aprobada.aprobar(persona(9), hoy()).unwrap();
    assert_eq!(
        aprobada.rechazar(persona(10), hoy(), "tarde"),
        Err(ErrorVentas::ReembolsoYaAprobado),
        "aprobada no se rechaza"
    );
}
