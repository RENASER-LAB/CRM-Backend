//! Comandos de la lista de espera y de los recordatorios: anotar, ofrecer el cupo (12 horas, solo con cupo libre), volver al
//! final de la cola al vencer, y registrar el envío de un recordatorio una sola vez.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod comun;

use comun::*;
use eventos_api::{FechaEventoId, InscripcionId, ProductoId};
use eventos_application::{DatosDeInscripcion, ErrorDeEventos};
use eventos_domain::{ErrorEventos, EstadoRecordatorio};
use kernel::{ContactoId, EmpresaId, MarcaId, Permiso};

const EMPRESA: EmpresaId = EmpresaId::desde(uuid::Uuid::from_u128(1));
const MARCA: MarcaId = MarcaId::desde(uuid::Uuid::from_u128(10));

fn atencion() -> kernel::Actor {
    actor(
        EMPRESA,
        7,
        &[Permiso::InscripcionesManejar, Permiso::EventosManejar],
    )
}

fn contacto(n: u128) -> ContactoId {
    ContactoId::desde(uuid(n))
}

/// Un evento de 1 cupo, lleno con la inscripción de 100, y a las 9:00 del 1/12.
async fn lleno() -> (Memoria, ProductoId, FechaEventoId, InscripcionId) {
    let m = Memoria::nueva(EMPRESA, lima(2026, 12, 1, 9, 0));
    let (producto, fecha) = m.evento(MARCA, "Taller", 100, Some(1));
    let d = DatosDeInscripcion {
        fecha,
        contacto: contacto(100),
        acompanantes: 0,
        limite_pago: None,
    };
    let id = inscripciones_cmd(&m)
        .inscribir(&atencion(), EMPRESA, d)
        .await
        .unwrap()
        .id;
    (m, producto, fecha, id)
}

#[tokio::test]
async fn anotar_pone_a_la_persona_al_final_y_no_se_repite() {
    let (m, _, fecha, _) = lleno().await;
    let c = espera_cmd(&m);
    c.anotar(&atencion(), EMPRESA, fecha, contacto(1)).await.unwrap();
    assert_eq!(
        c.anotar(&atencion(), EMPRESA, fecha, contacto(1))
            .await
            .unwrap_err(),
        ErrorDeEventos::YaEnEspera
    );
    assert_eq!(m.estado().espera.len(), 1);
    assert_eq!(m.estado().espera[0].espera.desde(), lima(2026, 12, 1, 9, 0));
}

#[tokio::test]
async fn con_la_fecha_llena_no_se_ofrece_y_al_liberarse_un_cupo_se_ofrece_al_mas_antiguo() {
    let (m, _, fecha, inscrita) = lleno().await;
    let c = espera_cmd(&m);
    c.anotar(&atencion(), EMPRESA, fecha, contacto(1)).await.unwrap();
    m.poner_hora(lima(2026, 12, 1, 10, 0));
    c.anotar(&atencion(), EMPRESA, fecha, contacto(2)).await.unwrap();
    assert!(
        c.ofrecer_siguiente(&atencion(), EMPRESA, fecha)
            .await
            .unwrap()
            .is_none(),
        "sin cupo libre no se ofrece"
    );
    inscripciones_cmd(&m)
        .cancelar(&atencion(), EMPRESA, inscrita)
        .await
        .unwrap();
    m.poner_hora(lima(2026, 12, 2, 8, 0));
    let o = c
        .ofrecer_siguiente(&atencion(), EMPRESA, fecha)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(o.contacto, contacto(1));
    assert_eq!(
        o.oferta.hasta(),
        lima(2026, 12, 2, 20, 0),
        "la oferta dura 12 horas"
    );
    assert!(
        c.ofrecer_siguiente(&atencion(), EMPRESA, fecha)
            .await
            .unwrap()
            .is_none(),
        "el cupo ya está reservado"
    );
}

#[tokio::test]
async fn la_oferta_vencida_deja_el_cupo_al_siguiente_y_la_persona_vuelve_al_final() {
    let (m, _, fecha, inscrita) = lleno().await;
    let c = espera_cmd(&m);
    c.anotar(&atencion(), EMPRESA, fecha, contacto(1)).await.unwrap();
    m.poner_hora(lima(2026, 12, 1, 10, 0));
    c.anotar(&atencion(), EMPRESA, fecha, contacto(2)).await.unwrap();
    inscripciones_cmd(&m)
        .cancelar(&atencion(), EMPRESA, inscrita)
        .await
        .unwrap();
    m.poner_hora(lima(2026, 12, 2, 8, 0));
    c.ofrecer_siguiente(&atencion(), EMPRESA, fecha).await.unwrap();
    // A las 12 horas justas vence la de 1: se ofrece a 2, que nunca tuvo oferta.
    m.poner_hora(lima(2026, 12, 2, 20, 0));
    let hechas = c.vencer_ofertas(&atencion(), EMPRESA, fecha).await.unwrap();
    assert_eq!(
        hechas.iter().map(|o| o.contacto).collect::<Vec<_>>(),
        vec![contacto(2)]
    );
    // Vence también la de 2: vuelve a tocarle a 1 (venció antes), y no a nadie con oferta vigente.
    m.poner_hora(lima(2026, 12, 3, 9, 0));
    let otra = c.vencer_ofertas(&atencion(), EMPRESA, fecha).await.unwrap();
    assert_eq!(
        otra.iter().map(|o| o.contacto).collect::<Vec<_>>(),
        vec![contacto(1)],
        "1 vuelve a ser ofrecida; hay un solo cupo"
    );
}

#[tokio::test]
async fn la_persona_con_oferta_vigente_se_inscribe_con_su_propio_cupo() {
    let (m, _, fecha, inscrita) = lleno().await;
    let esperando = espera_cmd(&m);
    esperando
        .anotar(&atencion(), EMPRESA, fecha, contacto(1))
        .await
        .unwrap();
    inscripciones_cmd(&m)
        .cancelar(&atencion(), EMPRESA, inscrita)
        .await
        .unwrap();
    esperando
        .ofrecer_siguiente(&atencion(), EMPRESA, fecha)
        .await
        .unwrap()
        .unwrap();
    let ajena = DatosDeInscripcion {
        fecha,
        contacto: contacto(2),
        acompanantes: 0,
        limite_pago: None,
    };
    assert_eq!(
        inscripciones_cmd(&m)
            .inscribir(&atencion(), EMPRESA, ajena)
            .await
            .unwrap_err(),
        ErrorDeEventos::SinCupo,
        "el cupo es de la oferta"
    );
    let propia = DatosDeInscripcion {
        fecha,
        contacto: contacto(1),
        acompanantes: 0,
        limite_pago: None,
    };
    inscripciones_cmd(&m)
        .inscribir(&atencion(), EMPRESA, propia)
        .await
        .unwrap();
    assert!(m.estado().espera.is_empty(), "al aceptar sale de la lista");
}

#[tokio::test]
async fn registrar_el_envio_de_un_recordatorio_una_sola_vez_por_inscripcion() {
    let (m, producto, _, inscrita) = lleno().await;
    let recordatorio = {
        let ahora = lima(2026, 12, 1, 9, 0);
        let fecha = m.estado().fechas[0].0;
        let mut lista = Vec::new();
        for (i, r) in eventos_domain::recordatorios_iniciales(lima(2026, 12, 20, 18, 0), ahora)
            .unwrap()
            .into_iter()
            .enumerate()
        {
            let id = eventos_api::RecordatorioId::desde(uuid(500 + i as u128));
            m.estado().recordatorios.push(FilaRecordatorio {
                id,
                fecha,
                producto,
                plantilla: kernel::PlantillaId::desde(uuid(9)),
                recordatorio: r,
            });
            lista.push(id);
        }
        lista[1]
    };
    let c = recordatorios_cmd(&m);
    assert!(
        c.registrar_envio(&atencion(), EMPRESA, recordatorio, inscrita, Some(mensaje(7)))
            .await
            .unwrap()
    );
    assert!(
        !c.registrar_envio(&atencion(), EMPRESA, recordatorio, inscrita, None)
            .await
            .unwrap(),
        "no se duplica"
    );
    assert_eq!(m.estado().envios.len(), 1);
    assert_eq!(m.auditoria_con("recordatorio.envio"), 1);
    c.marcar_enviado(&atencion(), EMPRESA, recordatorio)
        .await
        .unwrap();
    assert_eq!(
        m.estado().recordatorios[1].recordatorio.estado(),
        EstadoRecordatorio::Enviado
    );
    assert!(matches!(
        c.marcar_enviado(&atencion(), EMPRESA, recordatorio).await,
        Err(ErrorDeEventos::Regla(ErrorEventos::Transicion { .. }))
    ));
}

#[tokio::test]
async fn un_recordatorio_o_una_inscripcion_de_otra_fecha_no_existe() {
    // Seguridad: el envío solo se registra entre un recordatorio y una inscripción de la misma fecha, con eventos:manejar
    let (m, producto, _, inscrita) = lleno().await;
    let otra_fecha = eventos_api::FechaEventoId::desde(uuid(777));
    let id = eventos_api::RecordatorioId::desde(uuid(600));
    m.estado().recordatorios.push(FilaRecordatorio {
        id,
        fecha: otra_fecha,
        producto,
        plantilla: kernel::PlantillaId::desde(uuid(9)),
        recordatorio: eventos_domain::recordatorios_iniciales(
            lima(2026, 12, 20, 18, 0),
            lima(2026, 12, 1, 9, 0),
        )
        .unwrap()[0],
    });
    let c = recordatorios_cmd(&m);
    assert_eq!(
        c.registrar_envio(&atencion(), EMPRESA, id, inscrita, None)
            .await
            .unwrap_err(),
        ErrorDeEventos::NoExiste
    );
    let sin_permiso = actor(EMPRESA, 9, &[Permiso::EventosVer]);
    assert_eq!(
        c.registrar_envio(&sin_permiso, EMPRESA, id, inscrita, None)
            .await
            .unwrap_err(),
        ErrorDeEventos::SinPermiso
    );
    assert!(m.estado().envios.is_empty());
}
