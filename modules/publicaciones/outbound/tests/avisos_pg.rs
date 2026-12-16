//! Los avisos de una publicación contra PostgreSQL de prueba (spec 012 «Aclarado» 18, migración 0004): se guardan en la misma
//! transacción que la publicación, salen en su vista en orden y con su lámina, cada empresa ve solo los suyos y `crm_app`
//! solo puede leerlos y agregarlos. Sin base se salta, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{carrusel, empresa, marca, pool_migrado};
use kernel::MarcasVisibles;
use plataforma::bd::transaccion_de;
use publicaciones_application::ports::outbound::{AvisoDePublicacion, GuardarPublicacion, LeerPublicaciones};
use publicaciones_outbound::{EscrituraPublicacionesPg, LecturaPublicacionesPg};

fn aviso(codigo: &str, mensaje: &str, lamina: Option<u16>) -> AvisoDePublicacion {
    AvisoDePublicacion {
        codigo: codigo.into(),
        mensaje: mensaje.into(),
        lamina,
    }
}

#[tokio::test]
async fn los_avisos_se_guardan_con_la_publicacion_y_salen_en_su_vista_en_orden() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let m = marca(&pool, e).await;
    let mut nueva = carrusel(e, m, 2);
    nueva.avisos = vec![
        aviso(
            "control_de_calidad",
            "la lámina 2 no pasó el control de calidad",
            Some(2),
        ),
        aviso("caption_supera_limite", "caption supera 2200 caracteres", None),
    ];
    let escritura = EscrituraPublicacionesPg::nuevo(pool.clone());
    assert!(escritura.guardar(&nueva).await.unwrap());
    // Guardar otra vez el mismo id no duplica los avisos.
    assert!(!escritura.guardar(&nueva).await.unwrap());
    let vista = LecturaPublicacionesPg::nuevo(pool.clone())
        .ver(e, nueva.id, &MarcasVisibles::Todas)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(vista.avisos, nueva.avisos);
}

#[tokio::test]
async fn una_publicacion_sin_avisos_los_trae_vacios() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let m = marca(&pool, e).await;
    let nueva = carrusel(e, m, 1);
    EscrituraPublicacionesPg::nuevo(pool.clone())
        .guardar(&nueva)
        .await
        .unwrap();
    let vista = LecturaPublicacionesPg::nuevo(pool)
        .ver(e, nueva.id, &MarcasVisibles::Todas)
        .await
        .unwrap()
        .unwrap();
    assert!(vista.avisos.is_empty());
}

#[tokio::test]
async fn un_aviso_que_la_base_rechaza_deshace_toda_la_publicacion() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let m = marca(&pool, e).await;
    let mut nueva = carrusel(e, m, 1);
    // Una lámina que no existe en la publicación no rompe nada, pero un mensaje vacío sí rompe el CHECK de la tabla.
    nueva.avisos = vec![aviso("x", "", None)];
    let escritura = EscrituraPublicacionesPg::nuevo(pool.clone());
    assert!(escritura.guardar(&nueva).await.is_err());
    let lectura = LecturaPublicacionesPg::nuevo(pool);
    assert_eq!(
        lectura.ver(e, nueva.id, &MarcasVisibles::Todas).await.unwrap(),
        None,
        "la publicación no quedó a medias"
    );
}

#[tokio::test]
async fn cada_empresa_ve_solo_sus_avisos_y_la_app_no_los_cambia_ni_los_borra() {
    let Some(pool) = pool_migrado().await else { return };
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let m = marca(&pool, a).await;
    let mut nueva = carrusel(a, m, 1);
    nueva.avisos = vec![aviso(
        "promesa_no_permitida",
        "posible promesa no permitida",
        None,
    )];
    EscrituraPublicacionesPg::nuevo(pool.clone())
        .guardar(&nueva)
        .await
        .unwrap();
    let contar = |empresa| {
        let pool = pool.clone();
        async move {
            let mut tx = transaccion_de(&pool, empresa).await.unwrap();
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM publicaciones.publicacion_avisos")
                .fetch_one(&mut *tx)
                .await
                .unwrap()
        }
    };
    assert_eq!((contar(a).await, contar(b).await), (1, 0));
    for sql in [
        "UPDATE publicaciones.publicacion_avisos SET mensaje = 'otro'",
        "DELETE FROM publicaciones.publicacion_avisos",
        "TRUNCATE publicaciones.publicacion_avisos",
    ] {
        let mut tx = transaccion_de(&pool, a).await.unwrap();
        assert!(
            sqlx::query(sql).execute(&mut *tx).await.is_err(),
            "crm_app pudo: {sql}"
        );
    }
    // B no puede agregar un aviso a nombre de A.
    let mut tx = transaccion_de(&pool, b).await.unwrap();
    let ajeno = sqlx::query(
        "INSERT INTO publicaciones.publicacion_avisos (empresa_id, publicacion_id, orden, codigo, mensaje)
         VALUES ($1, $2, 9, 'x', 'y')",
    )
    .bind(a.valor())
    .bind(nueva.id.valor())
    .execute(&mut *tx)
    .await;
    assert!(ajeno.is_err());
}
