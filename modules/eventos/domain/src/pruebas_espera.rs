//! Pruebas de la lista de espera y su oferta de 12 horas. Los casos salen de «lista de espera, grupo del evento y recordar
//! saldo» de `scripts/probar-pagos.mjs` (frontend), más el plazo de la decisión 6 de la spec 020.

use crate::hora_de_prueba::lima;
use crate::{
    DURACION_OFERTA, ErrorEventos, EsperaDeCupo, Oferta, ofertas_vencidas, ofrecer_cupo, orden_de_cola,
    siguiente_a_ofrecer,
};
use kernel::ContactoId;
use time::Duration;
use uuid::Uuid;

/// Un instante cualquiera para las pruebas donde ninguna oferta vence.
const AHORA: time::OffsetDateTime = time::OffsetDateTime::UNIX_EPOCH;

fn contacto(n: u128) -> ContactoId {
    ContactoId::desde(Uuid::from_u128(n))
}

/// B llegó el 23/11 a las 8:00 y A el 22/11 a las 19:00, como en el frontend.
fn lista() -> Vec<EsperaDeCupo> {
    vec![
        EsperaDeCupo::nueva(contacto(2), lima(2026, 11, 23, 8, 0)),
        EsperaDeCupo::nueva(contacto(1), lima(2026, 11, 22, 19, 0)),
    ]
}

#[test]
fn la_oferta_dura_doce_horas() {
    // Aceptación: 020-E4
    assert_eq!(DURACION_OFERTA, Duration::hours(12));
    let o = Oferta::nueva(lima(2026, 11, 23, 9, 0)).unwrap();
    assert_eq!(o.hasta(), lima(2026, 11, 23, 21, 0));
    assert_eq!(o.ofrecida_en(), lima(2026, 11, 23, 9, 0));
}

#[test]
fn la_oferta_vale_hasta_un_instante_antes_de_las_doce_horas() {
    // Aceptación: 020-E4
    // Bordes: a 11 h 59 min 59 s sigue vigente; a las 12 h justas ya venció (la base exige ofrecido_hasta > ofrecido_en).
    let o = Oferta::nueva(lima(2026, 11, 23, 9, 0)).unwrap();
    assert!(o.vigente(lima(2026, 11, 23, 9, 0)));
    assert!(o.vigente(lima(2026, 11, 23, 20, 59) + Duration::seconds(59)));
    assert!(!o.vigente(lima(2026, 11, 23, 21, 0)));
    assert!(!o.vigente(lima(2026, 11, 24, 9, 0)));
}

#[test]
fn se_ofrece_al_mas_antiguo_que_aun_no_recibio_oferta() {
    // Aceptación: 020-E4
    let mut espera = lista();
    assert_eq!(siguiente_a_ofrecer(&espera, AHORA), Some(1), "A llegó primero");
    let ahora = lima(2026, 11, 23, 9, 0);
    assert_eq!(ofrecer_cupo(&mut espera, 1, ahora), Ok(Some(contacto(1))));
    assert!(espera[1].oferta().is_some());
    assert!(espera[0].oferta().is_none());
    assert_eq!(
        siguiente_a_ofrecer(&espera, AHORA),
        Some(0),
        "ofrecido el primero, sigue el otro"
    );
    assert_eq!(siguiente_a_ofrecer(&[], AHORA), None);
}

#[test]
fn con_la_fecha_llena_no_se_ofrece_nada() {
    // Aceptación: 020-E4
    let mut espera = lista();
    assert_eq!(ofrecer_cupo(&mut espera, 0, lima(2026, 11, 23, 9, 0)), Ok(None));
    assert_eq!(espera, lista(), "con el evento lleno la lista queda igual");
    assert_eq!(
        ofrecer_cupo(&mut [], 3, lima(2026, 11, 23, 9, 0)),
        Ok(None),
        "lista vacía"
    );
}

#[test]
fn una_oferta_vencida_pasa_al_siguiente() {
    // Aceptación: 020-E4
    let mut espera = lista();
    let t0 = lima(2026, 11, 23, 9, 0);
    ofrecer_cupo(&mut espera, 1, t0).unwrap();
    assert!(
        ofertas_vencidas(&espera, lima(2026, 11, 23, 20, 59)).is_empty(),
        "a las 11 h 59 min aún vale"
    );
    // Justo a las 12 horas vence la de A y el cupo se ofrece a B, que nunca tuvo oferta.
    let t12 = lima(2026, 11, 23, 21, 0);
    assert_eq!(ofertas_vencidas(&espera, t12), vec![contacto(1)]);
    assert_eq!(ofrecer_cupo(&mut espera, 1, t12), Ok(Some(contacto(2))));
    assert_eq!(espera[0].oferta().unwrap().hasta(), lima(2026, 11, 24, 9, 0));
}

#[test]
fn quien_dejo_vencer_su_oferta_vuelve_al_final_de_la_cola() {
    // Aceptación: 020-E4
    // Aclarado 14 del dueño: primero los que nunca tuvieron oferta (por llegada), después los de oferta vencida (por cuándo
    // venció), y nadie con una oferta vigente recibe otra.
    let mut espera = vec![
        EsperaDeCupo::nueva(contacto(1), lima(2026, 11, 22, 19, 0)),
        EsperaDeCupo::nueva(contacto(2), lima(2026, 11, 22, 20, 0)),
        EsperaDeCupo::nueva(contacto(3), lima(2026, 11, 22, 21, 0)),
    ];
    // A (1) recibe la oferta a las 9:00 y la deja vencer; B (2) la recibe a las 21:00 y la deja vencer a las 9:00 del día 24.
    let t0 = lima(2026, 11, 23, 9, 0);
    let t12 = lima(2026, 11, 23, 21, 0);
    assert_eq!(ofrecer_cupo(&mut espera, 1, t0), Ok(Some(contacto(1))));
    assert_eq!(ofrecer_cupo(&mut espera, 1, t12), Ok(Some(contacto(2))));
    // Con la de B vigente, el siguiente es C, que nunca tuvo oferta, antes que A, que ya la dejó vencer.
    assert_eq!(ofrecer_cupo(&mut espera, 1, t12), Ok(Some(contacto(3))));
    // Ya pasó el plazo de las tres: vuelven a entrar por cuándo venció la suya (A, B y C en ese orden).
    let t24 = lima(2026, 11, 25, 9, 0);
    assert_eq!(
        ofertas_vencidas(&espera, t24),
        vec![contacto(1), contacto(2), contacto(3)]
    );
    assert_eq!(
        ofrecer_cupo(&mut espera, 1, t24),
        Ok(Some(contacto(1))),
        "A venció primero: vuelve primero"
    );
    assert_eq!(
        espera[0].desde(),
        lima(2026, 11, 22, 19, 0),
        "conserva cuándo llegó"
    );
    assert_eq!(
        espera[0].oferta().unwrap().ofrecida_en(),
        t24,
        "su oferta nueva reemplaza la vencida"
    );
    assert_eq!(ofrecer_cupo(&mut espera, 1, t24), Ok(Some(contacto(2))));
    assert_eq!(ofrecer_cupo(&mut espera, 1, t24), Ok(Some(contacto(3))));
    assert_eq!(
        ofrecer_cupo(&mut espera, 1, t24),
        Ok(None),
        "las tres tienen oferta vigente: no hay a quién"
    );
}

#[test]
fn nadie_con_una_oferta_vigente_recibe_otra() {
    // Aceptación: 020-E4
    let mut e = EsperaDeCupo::nueva(contacto(1), lima(2026, 11, 22, 19, 0));
    e.ofrecer(lima(2026, 11, 23, 9, 0)).unwrap();
    assert_eq!(e.ofrecer(lima(2026, 11, 23, 9, 1)), Err(ErrorEventos::YaOfrecida));
    assert_eq!(
        e.ofrecer(lima(2026, 11, 23, 20, 59)),
        Err(ErrorEventos::YaOfrecida),
        "a las 11 h 59 min aún es suya"
    );
    assert!(!e.oferta_vencida(lima(2026, 11, 23, 20, 59)));
    // Ya vencida (a las 12 horas justas) se puede ofrecer de nuevo.
    let t12 = lima(2026, 11, 23, 21, 0);
    assert!(e.oferta_vencida(t12));
    assert!(!e.tiene_oferta_vigente(t12));
    assert_eq!(e.ofrecer(t12), Ok(()));
    assert!(e.tiene_oferta_vigente(t12));
}

#[test]
fn una_oferta_guardada_con_plazo_invalido_no_se_restaura() {
    // Aceptación: 020-E4
    let t = lima(2026, 11, 23, 9, 0);
    assert!(Oferta::restaurar(t, t).is_err());
    assert!(Oferta::restaurar(t, lima(2026, 11, 23, 8, 0)).is_err());
    let o = Oferta::restaurar(t, lima(2026, 11, 23, 10, 0)).unwrap();
    assert_eq!(EsperaDeCupo::restaurar(contacto(1), t, Some(o)).oferta(), Some(o));
}

#[test]
fn en_un_empate_de_llegada_gana_el_primero_de_la_lista() {
    // Aceptación: 020-E4
    let t = lima(2026, 11, 22, 19, 0);
    let espera = vec![
        EsperaDeCupo::nueva(contacto(5), t),
        EsperaDeCupo::nueva(contacto(6), t),
    ];
    assert_eq!(siguiente_a_ofrecer(&espera, AHORA), Some(0));
}

#[test]
fn una_oferta_que_se_sale_de_rango_es_un_error() {
    // Aceptación: 020-E4
    assert_eq!(
        Oferta::nueva(time::OffsetDateTime::new_utc(time::Date::MAX, time::Time::MAX)),
        Err(ErrorEventos::Desborde)
    );
}

#[test]
fn la_cola_ordena_primero_a_los_nuevos_y_despues_a_los_que_dejaron_vencer_su_oferta() {
    // Aceptación: 020-E4
    let mut espera = vec![
        EsperaDeCupo::nueva(contacto(1), lima(2026, 11, 22, 19, 0)),
        EsperaDeCupo::nueva(contacto(2), lima(2026, 11, 22, 20, 0)),
        EsperaDeCupo::nueva(contacto(3), lima(2026, 11, 22, 21, 0)),
    ];
    ofrecer_cupo(&mut espera, 1, lima(2026, 11, 23, 9, 0)).unwrap(); // A (1)
    let t = lima(2026, 11, 23, 21, 0);
    assert_eq!(
        orden_de_cola(&espera, t),
        vec![1, 2, 0],
        "B y C primero; A, que dejó vencer, al final"
    );
    assert_eq!(
        orden_de_cola(&espera, lima(2026, 11, 23, 10, 0)),
        vec![1, 2],
        "con la oferta vigente, A no está en la cola"
    );
    assert!(orden_de_cola(&[], t).is_empty());
}
