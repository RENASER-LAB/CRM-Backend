//! Comandos de la puerta: check-in por código (pasa, debe, ya ingresó), marcar y deshacer la llegada.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod comun;

use comun::*;
use eventos_api::{FechaEventoId, InscripcionId, PedidoItemId, ProductoId};
use eventos_application::{DatosDeInscripcion, ErrorDeEventos};
use eventos_domain::{ErrorEventos, ResultadoCheckin};
use kernel::{ContactoId, EmpresaId, MarcaId, MarcasVisibles, Permiso, UsuarioId};

const EMPRESA: EmpresaId = EmpresaId::desde(uuid::Uuid::from_u128(1));
const MARCA: MarcaId = MarcaId::desde(uuid::Uuid::from_u128(10));

fn puerta() -> kernel::Actor {
    actor(
        EMPRESA,
        7,
        &[Permiso::CheckinRegistrar, Permiso::InscripcionesManejar],
    )
}

/// Un evento de pago con una inscrita (TAL-0001) cuyo cobro es `pagado` de 28 000.
async fn con_inscrita(pagado: i64) -> (Memoria, ProductoId, FechaEventoId, InscripcionId, PedidoItemId) {
    let m = Memoria::nueva(EMPRESA, lima(2026, 12, 20, 17, 0));
    let (producto, fecha) = m.evento(MARCA, "Taller", 28_000, None);
    let h = inscripciones_cmd(&m)
        .inscribir(
            &puerta(),
            EMPRESA,
            DatosDeInscripcion {
                fecha,
                contacto: ContactoId::desde(uuid(100)),
                lead: None,
                acompanantes: 0,
                limite_pago: None,
            },
        )
        .await
        .unwrap();
    let item = h.pedido_item.unwrap();
    m.cobro(item, 28_000, pagado);
    (m, producto, fecha, h.id, item)
}

#[tokio::test]
async fn el_que_pago_todo_pasa_y_queda_registrada_su_llegada() {
    let (m, producto, _, id, _) = con_inscrita(28_000).await;
    let hecho = puerta_cmd(&m)
        .check_in(&puerta(), EMPRESA, producto, "tal 1")
        .await
        .unwrap();
    assert_eq!(hecho.resultado, ResultadoCheckin::Pasa);
    assert_eq!(hecho.inscripcion.id, id);
    assert_eq!(
        m.estado().inscripciones[0].inscripcion.llegada_en(),
        Some(lima(2026, 12, 20, 17, 0))
    );
    assert_eq!(m.auditoria_con("inscripcion.cambiar"), 1);
}

#[tokio::test]
async fn el_que_debe_pasa_y_se_le_cobra_ahi() {
    let (m, producto, ..) = con_inscrita(14_000).await;
    let hecho = puerta_cmd(&m)
        .check_in(&puerta(), EMPRESA, producto, "TAL-0001")
        .await
        .unwrap();
    assert_eq!(hecho.resultado, ResultadoCheckin::Debe);
    assert_eq!(
        hecho.deuda_centavos, 14_000,
        "lo que debe al llegar, para cobrarlo ahí"
    );
    assert!(m.estado().inscripciones[0].inscripcion.llegada_en().is_some());
}

#[tokio::test]
async fn la_segunda_lectura_dice_ya_ingreso_y_no_cambia_la_hora_ni_deja_otra_fila() {
    let (m, producto, ..) = con_inscrita(28_000).await;
    let c = puerta_cmd(&m);
    c.check_in(&puerta(), EMPRESA, producto, "TAL-0001")
        .await
        .unwrap();
    m.poner_hora(lima(2026, 12, 20, 18, 30));
    let otra = c
        .check_in(&puerta(), EMPRESA, producto, " tal-0001 ")
        .await
        .unwrap();
    assert_eq!(otra.resultado, ResultadoCheckin::YaIngreso);
    assert_eq!(
        m.estado().inscripciones[0].inscripcion.llegada_en(),
        Some(lima(2026, 12, 20, 17, 0))
    );
    assert_eq!(m.auditoria_con("inscripcion.cambiar"), 1);
}

#[tokio::test]
async fn un_codigo_que_no_existe_o_mal_escrito_no_es_valido() {
    let (m, producto, ..) = con_inscrita(28_000).await;
    let c = puerta_cmd(&m);
    for codigo in ["XYZ-9", "", "1234", "TAL-0002"] {
        assert_eq!(
            c.check_in(&puerta(), EMPRESA, producto, codigo)
                .await
                .unwrap_err(),
            ErrorDeEventos::NoExiste,
            "{codigo:?}"
        );
    }
    assert_eq!(m.auditoria_con("inscripcion.cambiar"), 0);
}

#[tokio::test]
async fn el_codigo_de_otro_evento_no_vale_en_este() {
    let (m, ..) = con_inscrita(28_000).await;
    let (otro, _) = m.evento(MARCA, "Retiro", 0, None);
    assert_eq!(
        puerta_cmd(&m)
            .check_in(&puerta(), EMPRESA, otro, "TAL-0001")
            .await
            .unwrap_err(),
        ErrorDeEventos::NoExiste
    );
}

#[tokio::test]
async fn a_quien_ya_llego_no_se_le_cancela_hasta_deshacer_su_llegada() {
    // Aceptación: 020-E14
    let (m, _, _, id, _) = con_inscrita(28_000).await;
    let (p, i) = (puerta_cmd(&m), inscripciones_cmd(&m));
    p.marcar_llegada(&puerta(), EMPRESA, id).await.unwrap();
    let antes = m.estado().inscripciones[0].inscripcion.clone();
    assert_eq!(
        i.cancelar(&puerta(), EMPRESA, id).await,
        Err(ErrorDeEventos::Regla(ErrorEventos::YaIngreso))
    );
    assert_eq!(m.estado().inscripciones[0].inscripcion, antes);
    p.deshacer_llegada(&puerta(), EMPRESA, id).await.unwrap();
    i.cancelar(&puerta(), EMPRESA, id).await.unwrap();
}

#[tokio::test]
async fn una_inscripcion_cancelada_no_pasa() {
    let (m, producto, _, id, _) = con_inscrita(28_000).await;
    inscripciones_cmd(&m)
        .cancelar(&puerta(), EMPRESA, id)
        .await
        .unwrap();
    let r = puerta_cmd(&m)
        .check_in(&puerta(), EMPRESA, producto, "TAL-0001")
        .await;
    assert_eq!(
        r.unwrap_err(),
        ErrorDeEventos::Regla(ErrorEventos::InscripcionCancelada)
    );
    assert_eq!(m.estado().inscripciones[0].inscripcion.llegada_en(), None);
}

#[tokio::test]
async fn una_gratuita_no_pide_cobro_ni_debe() {
    let m = Memoria::nueva(EMPRESA, lima(2026, 12, 20, 17, 0));
    let (producto, fecha) = m.evento(MARCA, "Webinar", 0, None);
    inscripciones_cmd(&m)
        .inscribir(
            &puerta(),
            EMPRESA,
            DatosDeInscripcion {
                fecha,
                contacto: ContactoId::desde(uuid(100)),
                lead: None,
                acompanantes: 2,
                limite_pago: None,
            },
        )
        .await
        .unwrap();
    let hecho = puerta_cmd(&m)
        .check_in(&puerta(), EMPRESA, producto, "WEB-1")
        .await
        .unwrap();
    assert_eq!(hecho.resultado, ResultadoCheckin::Pasa);
    assert_eq!(
        m.estado().viajes_cobros,
        0,
        "sin pedido no se le pregunta a ventas"
    );
}

#[tokio::test]
async fn marcar_la_llegada_por_id_y_deshacerla() {
    let (m, _, _, id, _) = con_inscrita(14_000).await;
    let c = puerta_cmd(&m);
    assert_eq!(
        c.marcar_llegada(&puerta(), EMPRESA, id).await.unwrap().resultado,
        ResultadoCheckin::Debe
    );
    assert_eq!(
        c.marcar_llegada(&puerta(), EMPRESA, id).await.unwrap().resultado,
        ResultadoCheckin::YaIngreso
    );
    c.deshacer_llegada(&puerta(), EMPRESA, id).await.unwrap();
    assert_eq!(m.estado().inscripciones[0].inscripcion.llegada_en(), None);
    c.deshacer_llegada(&puerta(), EMPRESA, id).await.unwrap();
    assert_eq!(
        m.auditoria_con("inscripcion.cambiar"),
        2,
        "deshacer dos veces no deja una tercera fila"
    );
    assert_eq!(
        c.marcar_llegada(&puerta(), EMPRESA, id).await.unwrap().resultado,
        ResultadoCheckin::Debe,
        "se puede volver a marcar"
    );
}

#[tokio::test]
async fn sin_el_permiso_de_la_puerta_o_con_una_marca_ajena_no_se_entra() {
    // Seguridad: el check-in exige checkin:registrar, la empresa propia y una marca que se ve
    let (m, producto, _, id, _) = con_inscrita(28_000).await;
    let c = puerta_cmd(&m);
    let solo_inscribir = actor(EMPRESA, 8, &[Permiso::InscripcionesManejar]);
    assert_eq!(
        c.check_in(&solo_inscribir, EMPRESA, producto, "TAL-0001")
            .await
            .unwrap_err(),
        ErrorDeEventos::SinPermiso
    );
    assert_eq!(
        c.marcar_llegada(&solo_inscribir, EMPRESA, id).await.unwrap_err(),
        ErrorDeEventos::SinPermiso
    );
    let otra = EmpresaId::desde(uuid(2));
    m.estado().empresas.insert(otra);
    assert_eq!(
        c.check_in(&puerta(), otra, producto, "TAL-0001")
            .await
            .unwrap_err(),
        ErrorDeEventos::EmpresaNoExiste
    );
    m.estado().marcas.insert(
        UsuarioId::desde(uuid(7)),
        MarcasVisibles::Solo(vec![MarcaId::desde(uuid(99))]),
    );
    assert_eq!(
        c.check_in(&puerta(), EMPRESA, producto, "TAL-0001")
            .await
            .unwrap_err(),
        ErrorDeEventos::NoExiste
    );
    assert_eq!(
        c.marcar_llegada(&puerta(), EMPRESA, id).await.unwrap_err(),
        ErrorDeEventos::NoExiste
    );
    assert_eq!(
        c.deshacer_llegada(&puerta(), EMPRESA, id).await.unwrap_err(),
        ErrorDeEventos::NoExiste
    );
    assert_eq!(m.estado().inscripciones[0].inscripcion.llegada_en(), None);
}
