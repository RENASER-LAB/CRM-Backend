//! Pruebas de la inscripción: estados, acompañantes, check-in y grupo. Van aparte para que `inscripcion.rs` no pase de 300
//! líneas. Los casos de check-in salen de «check-in» y «entradas con QR» de `scripts/probar-pagos.mjs` (frontend).

use crate::hora_de_prueba::lima;
use crate::{
    Acompanantes, CodigoEntrada, Deuda, ErrorEventos, EstadoInscripcion, Inscripcion, InscripcionGuardada,
    NuevaInscripcion, ResultadoCheckin,
};

fn nueva(gratuita: bool, acompanantes: i16) -> Inscripcion {
    Inscripcion::registrar(NuevaInscripcion {
        codigo: CodigoEntrada::leer("TAL-0001").unwrap(),
        acompanantes: Acompanantes::nuevo(acompanantes).unwrap(),
        limite_pago: Some(lima(2026, 12, 12, 23, 59)),
        gratuita,
        ahora: lima(2026, 12, 1, 9, 0),
    })
}

#[test]
fn registrada_pasa_a_confirmada_y_de_ahi_a_cancelada() {
    // Aceptación: 020-E5
    let mut i = nueva(false, 0);
    assert_eq!(i.estado(), EstadoInscripcion::Registrada);
    i.confirmar().unwrap();
    assert_eq!(i.estado(), EstadoInscripcion::Confirmada);
    i.cancelar().unwrap();
    assert_eq!(i.estado(), EstadoInscripcion::Cancelada);
}

#[test]
fn una_inscripcion_registrada_tambien_se_puede_cancelar_y_libera_su_cupo() {
    // Aceptación: 020-E5
    // Aclarado 15 del dueño (2026-12-16): cancelar sin pagar es válido y libera el cupo.
    let mut i = nueva(false, 2);
    assert_eq!(i.ocupa(), 3);
    i.cancelar().unwrap();
    assert_eq!(i.estado(), EstadoInscripcion::Cancelada);
    assert_eq!(i.ocupa(), 0);
}

#[test]
fn a_quien_ya_llego_no_se_le_cancela_hasta_deshacer_su_llegada() {
    // Aceptación: 020-E14
    for gratuita in [true, false] {
        let mut i = nueva(gratuita, 1);
        i.registrar_llegada(lima(2026, 12, 7, 9, 0), Deuda::Saldada)
            .unwrap();
        let antes = i.clone();
        assert_eq!(i.cancelar(), Err(ErrorEventos::YaIngreso));
        assert_eq!(i, antes, "no cambia nada");
        i.deshacer_llegada();
        i.cancelar().unwrap();
        assert_eq!(i.estado(), EstadoInscripcion::Cancelada);
    }
}

#[test]
fn una_ya_cancelada_con_llegada_dice_su_estado_y_no_que_ingreso() {
    // Las hay guardadas: antes de esta regla, cancelar o anular el pedido no miraba la llegada.
    let mut i = Inscripcion::restaurar(InscripcionGuardada {
        codigo: CodigoEntrada::leer("TAL-0001").unwrap(),
        estado: EstadoInscripcion::Cancelada,
        acompanantes: Acompanantes::nuevo(0).unwrap(),
        limite_pago: None,
        registrada_en: lima(2026, 12, 1, 9, 0),
        llegada_en: Some(lima(2026, 12, 7, 9, 0)),
        en_grupo_en: None,
    });
    assert_eq!(
        i.cancelar(),
        Err(ErrorEventos::Transicion {
            desde: "cancelada",
            a: "cancelada"
        })
    );
}

#[test]
fn la_inscripcion_gratuita_nace_confirmada() {
    // Aceptación: 020-E5
    assert_eq!(nueva(true, 0).estado(), EstadoInscripcion::Confirmada);
    assert_eq!(nueva(false, 0).estado(), EstadoInscripcion::Registrada);
}

#[test]
fn cualquier_otra_transicion_falla_y_deja_el_estado_como_estaba() {
    // Aceptación: 020-E5
    let esperado = |desde, a| ErrorEventos::Transicion { desde, a };
    let mut confirmada = nueva(true, 0);
    assert_eq!(confirmada.confirmar(), Err(esperado("confirmada", "confirmada")));
    assert_eq!(confirmada.estado(), EstadoInscripcion::Confirmada);
    confirmada.cancelar().unwrap();
    assert_eq!(confirmada.confirmar(), Err(esperado("cancelada", "confirmada")));
    assert_eq!(confirmada.cancelar(), Err(esperado("cancelada", "cancelada")));
    assert_eq!(confirmada.estado(), EstadoInscripcion::Cancelada);
    let mut registrada_cancelada = nueva(false, 0);
    registrada_cancelada.cancelar().unwrap();
    assert_eq!(
        registrada_cancelada.confirmar(),
        Err(esperado("cancelada", "confirmada"))
    );
}

#[test]
fn el_estado_se_lee_y_se_escribe_por_su_texto() {
    // Aceptación: 020-E5
    for e in [
        EstadoInscripcion::Registrada,
        EstadoInscripcion::Confirmada,
        EstadoInscripcion::Cancelada,
    ] {
        assert_eq!(EstadoInscripcion::desde_texto(e.como_texto()), Ok(e));
    }
    assert!(EstadoInscripcion::desde_texto("pagada").is_err());
}

#[test]
fn unos_acompanantes_negativos_no_se_construyen() {
    // Aceptación: 020-E7
    assert!(Acompanantes::nuevo(-1).is_err());
    assert!(Acompanantes::nuevo(i16::MIN).is_err());
    assert_eq!(Acompanantes::nuevo(0).unwrap().personas(), 1);
    assert_eq!(Acompanantes::nuevo(2).unwrap().personas(), 3);
    assert_eq!(Acompanantes::nuevo(i16::MAX).unwrap().cuantos(), 32767);
}

#[test]
fn el_checkin_pasa_o_debe_segun_la_deuda() {
    // Aceptación: 020-E2
    // «pasa» con el saldo en 0 y «debe» (pasa y se le cobra ahí) con deuda: casos 1 y 2 de «check-in» del frontend.
    let mut paga = nueva(false, 0);
    let hora = lima(2026, 12, 7, 9, 2);
    assert_eq!(
        paga.registrar_llegada(hora, Deuda::Saldada),
        Ok(ResultadoCheckin::Pasa)
    );
    assert_eq!(paga.llegada_en(), Some(hora));
    let mut debe = nueva(false, 0);
    assert_eq!(
        debe.registrar_llegada(hora, Deuda::Pendiente),
        Ok(ResultadoCheckin::Debe)
    );
    assert_eq!(
        debe.llegada_en(),
        Some(hora),
        "el que debe también pasa y queda registrado"
    );
}

#[test]
fn repetir_el_checkin_dice_ya_ingreso_y_no_cambia_la_hora() {
    // Aceptación: 020-E2
    // Frontend: «marcar dos veces no cambia la hora» y «la segunda vez avisa que ya ingresó».
    let mut i = nueva(false, 0);
    let primera = lima(2026, 12, 7, 9, 0);
    i.registrar_llegada(primera, Deuda::Saldada).unwrap();
    for deuda in [Deuda::Saldada, Deuda::Pendiente] {
        assert_eq!(
            i.registrar_llegada(lima(2026, 12, 7, 9, 30), deuda),
            Ok(ResultadoCheckin::YaIngreso)
        );
        assert_eq!(i.llegada_en(), Some(primera));
    }
}

#[test]
fn la_llegada_se_puede_deshacer_y_volver_a_registrar() {
    // Aceptación: 020-E2
    let mut i = nueva(false, 0);
    i.registrar_llegada(lima(2026, 12, 7, 9, 0), Deuda::Saldada)
        .unwrap();
    i.deshacer_llegada();
    assert_eq!(i.llegada_en(), None);
    i.deshacer_llegada();
    assert_eq!(i.llegada_en(), None, "deshacer dos veces no falla");
    let otra = lima(2026, 12, 7, 10, 0);
    assert_eq!(
        i.registrar_llegada(otra, Deuda::Pendiente),
        Ok(ResultadoCheckin::Debe)
    );
    assert_eq!(i.llegada_en(), Some(otra));
}

#[test]
fn una_inscripcion_cancelada_no_pasa() {
    // Aceptación: 020-E2
    let mut i = nueva(true, 1);
    i.cancelar().unwrap();
    for deuda in [Deuda::Saldada, Deuda::Pendiente] {
        assert_eq!(
            i.registrar_llegada(lima(2026, 12, 7, 9, 0), deuda),
            Err(ErrorEventos::InscripcionCancelada)
        );
    }
    assert_eq!(i.llegada_en(), None);
}

#[test]
fn el_resultado_del_checkin_tiene_su_texto_estable() {
    // Aceptación: 020-E2
    assert_eq!(ResultadoCheckin::Pasa.como_texto(), "pasa");
    assert_eq!(ResultadoCheckin::Debe.como_texto(), "debe");
    assert_eq!(ResultadoCheckin::YaIngreso.como_texto(), "ya-ingreso");
}

#[test]
fn al_grupo_entra_quien_pago_todo_y_aun_no_esta() {
    // Misma regla que «lista de espera, grupo del evento y recordar saldo» del frontend: solo quien pagó todo.
    let ahora = lima(2026, 12, 7, 11, 0);
    let mut paga = nueva(false, 0);
    assert!(paga.falta_en_grupo(Deuda::Saldada));
    assert!(
        !paga.falta_en_grupo(Deuda::Pendiente),
        "quien separó con el 50 % no entra"
    );
    assert_eq!(
        paga.agregar_al_grupo(ahora, Deuda::Pendiente),
        Err(ErrorEventos::ConDeuda)
    );
    paga.agregar_al_grupo(ahora, Deuda::Saldada).unwrap();
    assert!(
        !paga.falta_en_grupo(Deuda::Saldada),
        "el que ya está en el grupo no vuelve a la lista"
    );
    paga.agregar_al_grupo(lima(2026, 12, 8, 9, 0), Deuda::Saldada)
        .unwrap();
    assert_eq!(
        paga.en_grupo_en(),
        Some(ahora),
        "repetirlo conserva la primera hora"
    );
}

#[test]
fn una_cancelada_no_entra_al_grupo() {
    let mut i = nueva(true, 0);
    i.cancelar().unwrap();
    assert!(!i.falta_en_grupo(Deuda::Saldada));
    assert_eq!(
        i.agregar_al_grupo(lima(2026, 12, 7, 9, 0), Deuda::Saldada),
        Err(ErrorEventos::InscripcionCancelada)
    );
}

#[test]
fn ocupa_la_persona_y_sus_acompanantes_salvo_que_este_cancelada() {
    // Aceptación: 020-E3
    assert_eq!(nueva(false, 0).ocupa(), 1);
    assert_eq!(nueva(false, 2).ocupa(), 3);
    let mut i = nueva(true, 2);
    i.cancelar().unwrap();
    assert_eq!(i.ocupa(), 0);
}

#[test]
fn restaurar_devuelve_lo_que_se_guardo() {
    let g = InscripcionGuardada {
        codigo: CodigoEntrada::leer("RET-0003").unwrap(),
        estado: EstadoInscripcion::Confirmada,
        acompanantes: Acompanantes::nuevo(1).unwrap(),
        limite_pago: None,
        registrada_en: lima(2026, 11, 20, 8, 0),
        llegada_en: Some(lima(2026, 12, 7, 9, 0)),
        en_grupo_en: None,
    };
    let i = Inscripcion::restaurar(g.clone());
    assert_eq!(i.codigo().to_string(), "RET-0003");
    assert_eq!(
        (i.estado(), i.acompanantes().cuantos()),
        (EstadoInscripcion::Confirmada, 1)
    );
    assert_eq!(
        (i.registrada_en(), i.llegada_en(), i.limite_pago()),
        (g.registrada_en, g.llegada_en, None)
    );
}
