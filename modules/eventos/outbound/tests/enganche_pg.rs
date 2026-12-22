//! El enganche con ventas: confirmar la inscripción dentro de la transacción del pago, cancelarla al anular el pedido y dar la
//! separación de un pedido. Corren sobre la conexión de una transacción; si esa transacción se deshace, no queda nada.
#![allow(clippy::unwrap_used, clippy::panic)]

mod comun;

use comun::*;
use eventos_application::CargarInscripcion;
use eventos_outbound::{
    cancelar_inscripciones_de_items, confirmar_inscripciones_de_items, separacion_de_items,
};
use plataforma::bd;

#[tokio::test]
async fn aprobar_el_pago_confirma_la_inscripcion_en_la_misma_transaccion() {
    let Some(b) = bases().await else { return };
    let e = entorno(&b, 1).await;
    let ev = crear_evento(&b, &e, "Taller", 28_000, None).await;
    let w = escritura(&b);
    let h = eventos_application::GuardarInscripcion::inscribir(
        &w,
        e.empresa,
        &autor(),
        &pedida(&ev, e.contactos[0], 0, false),
    )
    .await
    .unwrap();
    let item = h.pedido_item.unwrap().valor();
    // Si la transacción del pago se deshace (la confirmación o el pago fallaron), la inscripción sigue registrada.
    let mut tx = bd::transaccion_de(&b.app, e.empresa).await.unwrap();
    assert_eq!(
        confirmar_inscripciones_de_items(&mut tx, e.empresa, &autor(), &[item])
            .await
            .unwrap(),
        1
    );
    tx.rollback().await.unwrap();
    assert_eq!(estado(&w, &e, h.id).await, "registrada");
    // Si se confirma, queda confirmada, con su auditoría; repetirlo no cambia nada ni falla (el segundo pago).
    let mut tx = bd::transaccion_de(&b.app, e.empresa).await.unwrap();
    assert_eq!(
        confirmar_inscripciones_de_items(&mut tx, e.empresa, &autor(), &[item])
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        confirmar_inscripciones_de_items(&mut tx, e.empresa, &autor(), &[item])
            .await
            .unwrap(),
        0
    );
    tx.commit().await.unwrap();
    assert_eq!(estado(&w, &e, h.id).await, "confirmada");
}

#[tokio::test]
async fn anular_el_pedido_cancela_la_inscripcion_y_libera_su_cupo() {
    let Some(b) = bases().await else { return };
    let e = entorno(&b, 2).await;
    let ev = crear_evento(&b, &e, "Taller", 28_000, Some(1)).await;
    let w = escritura(&b);
    let h = eventos_application::GuardarInscripcion::inscribir(
        &w,
        e.empresa,
        &autor(),
        &pedida(&ev, e.contactos[0], 0, false),
    )
    .await
    .unwrap();
    let r = eventos_application::GuardarInscripcion::inscribir(
        &w,
        e.empresa,
        &autor(),
        &pedida(&ev, e.contactos[1], 0, false),
    )
    .await;
    assert_eq!(r.unwrap_err(), eventos_application::ErrorGuardar::SinCupo);
    let mut tx = bd::transaccion_de(&b.app, e.empresa).await.unwrap();
    assert_eq!(
        cancelar_inscripciones_de_items(&mut tx, e.empresa, &autor(), &[h.pedido_item.unwrap().valor()])
            .await
            .unwrap(),
        1
    );
    tx.commit().await.unwrap();
    assert_eq!(estado(&w, &e, h.id).await, "cancelada");
    assert!(
        eventos_application::GuardarInscripcion::inscribir(
            &w,
            e.empresa,
            &autor(),
            &pedida(&ev, e.contactos[1], 0, false)
        )
        .await
        .is_ok()
    );
}

#[tokio::test]
async fn un_item_de_otra_empresa_no_toca_la_inscripcion_y_la_separacion_sale_del_evento() {
    // Seguridad: el enganche trabaja con la empresa fijada; un ítem de otra empresa no existe.
    let Some(b) = bases().await else { return };
    let (e, otra) = (entorno(&b, 1).await, entorno(&b, 1).await);
    let ev = crear_evento(&b, &e, "Taller", 28_000, None).await;
    let w = escritura(&b);
    let h = eventos_application::GuardarInscripcion::inscribir(
        &w,
        e.empresa,
        &autor(),
        &pedida(&ev, e.contactos[0], 0, false),
    )
    .await
    .unwrap();
    let item = h.pedido_item.unwrap().valor();
    let mut tx = bd::transaccion_de(&b.app, otra.empresa).await.unwrap();
    assert_eq!(
        confirmar_inscripciones_de_items(&mut tx, otra.empresa, &autor(), &[item])
            .await
            .unwrap(),
        0
    );
    drop(tx);
    assert_eq!(estado(&w, &e, h.id).await, "registrada");
    assert_eq!(
        separacion_de_items(&b.app, e.empresa, &[item]).await.unwrap(),
        Some(50)
    );
    assert_eq!(
        separacion_de_items(&b.app, otra.empresa, &[item]).await.unwrap(),
        None
    );
    assert_eq!(
        separacion_de_items(&b.app, e.empresa, &[uuid::Uuid::new_v4()])
            .await
            .unwrap(),
        None,
        "sin inscripción no hay separación"
    );
}

#[tokio::test]
async fn anular_el_pedido_de_quien_ya_llego_lo_cancela_como_hasta_ahora() {
    let Some(b) = bases().await else { return };
    let e = entorno(&b, 1).await;
    let ev = crear_evento(&b, &e, "Taller", 28_000, None).await;
    let w = escritura(&b);
    let pedida = pedida(&ev, e.contactos[0], 0, false);
    let h = eventos_application::GuardarInscripcion::inscribir(&w, e.empresa, &autor(), &pedida)
        .await
        .unwrap();
    let mut tx = bd::transaccion_de(&b.app, e.empresa).await.unwrap();
    sqlx::query("UPDATE eventos.inscripciones SET llegada_en = now() WHERE empresa_id = $1 AND id = $2")
        .bind(e.empresa.valor())
        .bind(h.id.valor())
        .execute(&mut *tx)
        .await
        .unwrap();
    let items = [h.pedido_item.unwrap().valor()];
    let canceladas = cancelar_inscripciones_de_items(&mut tx, e.empresa, &autor(), &items).await;
    assert_eq!(canceladas.unwrap(), 1);
    tx.commit().await.unwrap();
    assert_eq!(estado(&w, &e, h.id).await, "cancelada");
}

/// El estado de una inscripción como lo ve el adaptador de escritura.
async fn estado(w: &Escritura, e: &Entorno, id: eventos_api::InscripcionId) -> String {
    CargarInscripcion::por_id(w, e.empresa, id)
        .await
        .unwrap()
        .unwrap()
        .inscripcion
        .estado()
        .como_texto()
        .into()
}
