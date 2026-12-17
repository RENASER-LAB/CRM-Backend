//! Pruebas de los recordatorios: los 3 iniciales, la hora ya pasada, el envío y la reprogramación. Van aparte para que
//! `recordatorios.rs` no pase de 300 líneas.

use crate::hora_de_prueba::lima;
use crate::{ErrorEventos, EstadoRecordatorio, MomentoRecordatorio, Recordatorio, recordatorios_iniciales};

#[test]
fn un_evento_nuevo_nace_con_tres_recordatorios_segun_su_fecha() {
    // Aceptación: 020-E6
    // Frontend (`armarEvento`): confirmación, «24 h antes, con el QR» y «2 h antes», todos «programado».
    let inicio = lima(2026, 12, 7, 18, 0);
    let ahora = lima(2026, 11, 23, 10, 0);
    let r = recordatorios_iniciales(inicio, ahora).unwrap();
    let momentos: Vec<_> = r.iter().map(Recordatorio::momento).collect();
    assert_eq!(momentos, MomentoRecordatorio::INICIALES);
    assert_eq!(r[0].programado_para(), ahora);
    assert_eq!(r[1].programado_para(), lima(2026, 12, 6, 18, 0));
    assert_eq!(r[2].programado_para(), lima(2026, 12, 7, 16, 0));
    assert!(r.iter().all(|x| x.estado() == EstadoRecordatorio::Programado));
}

#[test]
fn las_etiquetas_son_las_del_frontend() {
    // Aceptación: 020-E6
    assert_eq!(
        MomentoRecordatorio::Confirmacion.etiqueta(true),
        "Confirmación de pago"
    );
    assert_eq!(
        MomentoRecordatorio::Confirmacion.etiqueta(false),
        "Confirmación al registrarse"
    );
    assert_eq!(
        MomentoRecordatorio::ConQr24Horas.etiqueta(true),
        "24 h antes, con el QR"
    );
    assert_eq!(MomentoRecordatorio::Antes2Horas.etiqueta(false), "2 h antes");
    for m in MomentoRecordatorio::INICIALES {
        assert_eq!(MomentoRecordatorio::desde_texto(m.como_texto()), Ok(m));
    }
    assert!(MomentoRecordatorio::desde_texto("despues").is_err());
}

#[test]
fn un_recordatorio_con_la_hora_ya_pasada_se_manda_de_inmediato_decision_del_dueno() {
    // Aceptación: 020-E6
    // Aclarado 13 del dueño (2026-12-16): un recordatorio con la hora ya pasada se manda de inmediato, no se salta.
    // Evento en 10 h: el de 24 h cae en el pasado y el de 2 h aún no.
    let ahora = lima(2026, 12, 7, 8, 0);
    let r = recordatorios_iniciales(lima(2026, 12, 7, 18, 0), ahora).unwrap();
    assert_eq!(r.len(), 3);
    assert!(r[1].programado_para() < ahora);
    assert!(
        r[1].toca_enviar(ahora),
        "el atrasado sale en cuanto corre el trabajo"
    );
    assert!(!r[2].toca_enviar(ahora));
}

#[test]
fn un_recordatorio_toca_enviar_justo_a_su_hora_y_solo_si_esta_programado() {
    // Aceptación: 020-E6
    let hora = lima(2026, 12, 6, 18, 0);
    let mut r = Recordatorio::restaurar(
        MomentoRecordatorio::ConQr24Horas,
        hora,
        EstadoRecordatorio::Programado,
    );
    assert!(!r.toca_enviar(lima(2026, 12, 6, 17, 59)));
    assert!(r.toca_enviar(hora));
    r.marcar_enviado().unwrap();
    assert!(
        !r.toca_enviar(lima(2026, 12, 7, 0, 0)),
        "uno enviado no se vuelve a enviar"
    );
}

#[test]
fn un_recordatorio_solo_sale_de_programado() {
    // Aceptación: 020-E6
    let hora = lima(2026, 12, 6, 18, 0);
    let nuevo = || {
        Recordatorio::restaurar(
            MomentoRecordatorio::Antes2Horas,
            hora,
            EstadoRecordatorio::Programado,
        )
    };
    let mut enviado = nuevo();
    enviado.marcar_enviado().unwrap();
    assert_eq!(
        enviado.cancelar(),
        Err(ErrorEventos::Transicion {
            desde: "enviado",
            a: "cancelado"
        })
    );
    assert_eq!(
        enviado.marcar_enviado(),
        Err(ErrorEventos::Transicion {
            desde: "enviado",
            a: "enviado"
        })
    );
    let mut cancelado = nuevo();
    cancelado.cancelar().unwrap();
    assert_eq!(
        cancelado.marcar_enviado(),
        Err(ErrorEventos::Transicion {
            desde: "cancelado",
            a: "enviado"
        })
    );
    assert!(!cancelado.toca_enviar(lima(2026, 12, 9, 0, 0)));
    for e in [
        EstadoRecordatorio::Programado,
        EstadoRecordatorio::Enviado,
        EstadoRecordatorio::Cancelado,
    ] {
        assert_eq!(EstadoRecordatorio::desde_texto(e.como_texto()), Ok(e));
    }
    assert!(EstadoRecordatorio::desde_texto("pendiente").is_err());
}

#[test]
fn una_fecha_en_el_limite_del_tiempo_no_desborda_en_silencio() {
    // Aceptación: 020-E6
    let minima = time::OffsetDateTime::new_utc(time::Date::MIN, time::Time::MIDNIGHT);
    assert_eq!(
        recordatorios_iniciales(minima, lima(2026, 11, 23, 10, 0)),
        Err(ErrorEventos::Desborde)
    );
}

#[test]
fn al_cambiar_la_fecha_se_reprograman_solo_los_no_enviados_de_24_y_2_horas() {
    // Aceptación: 020-E6
    // Aclarado 20 del dueño: la confirmación no se mueve; si la hora nueva ya pasó, sale de inmediato.
    let ahora = lima(2026, 12, 1, 9, 0);
    let mut r = recordatorios_iniciales(lima(2026, 12, 20, 18, 0), ahora).unwrap();
    let nuevo_inicio = lima(2026, 12, 25, 10, 0);
    assert_eq!(
        r[0].reprogramar(nuevo_inicio),
        Ok(false),
        "la confirmación no se mueve"
    );
    assert_eq!(r[0].programado_para(), ahora);
    assert_eq!(r[1].reprogramar(nuevo_inicio), Ok(true));
    assert_eq!(r[1].programado_para(), lima(2026, 12, 24, 10, 0));
    assert_eq!(r[2].reprogramar(nuevo_inicio), Ok(true));
    assert_eq!(r[2].programado_para(), lima(2026, 12, 25, 8, 0));
    assert_eq!(
        r[2].reprogramar(nuevo_inicio),
        Ok(false),
        "la misma hora no cambia nada"
    );
    // Uno enviado o cancelado no se toca.
    r[1].marcar_enviado().unwrap();
    r[2].cancelar().unwrap();
    assert_eq!(r[1].reprogramar(lima(2027, 1, 1, 9, 0)), Ok(false));
    assert_eq!(r[2].reprogramar(lima(2027, 1, 1, 9, 0)), Ok(false));
    assert_eq!(r[1].programado_para(), lima(2026, 12, 24, 10, 0));
    // Una hora nueva que ya pasó sale de inmediato.
    let mut tarde = recordatorios_iniciales(lima(2026, 12, 20, 18, 0), ahora).unwrap()[1];
    assert_eq!(tarde.reprogramar(lima(2026, 12, 1, 12, 0)), Ok(true));
    assert!(tarde.toca_enviar(ahora));
    let minima = time::OffsetDateTime::new_utc(time::Date::MIN, time::Time::MIDNIGHT);
    assert_eq!(tarde.reprogramar(minima), Err(ErrorEventos::Desborde));
}
