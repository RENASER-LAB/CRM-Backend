//! Las reglas por red de cada marca contra PostgreSQL 18 de prueba: guardar y cargar por (marca, red, formato), cambiar los
//! topes sin duplicar, las restricciones de la tabla y el aislamiento por empresa (spec 012, T6; regla I-001).
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{empresa, marca, pool_migrado};
use kernel::MarcaId;
use plataforma::bd::transaccion_de;
use publicaciones_application::ports::outbound::{CargarReglaRed, ErrorGuardarReglaRed, GuardarReglaRed};
use publicaciones_domain::{Formato, Plataforma, ReglaRed};
use publicaciones_outbound::ReglasRedPg;
use uuid::Uuid;

#[tokio::test]
async fn guarda_y_carga_cada_red_y_formato_por_separado_y_sin_regla_no_inventa_topes() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let m = marca(&pool, e).await;
    let reglas = ReglasRedPg::nuevo(pool.clone());
    let ig = ReglaRed::nueva(Plataforma::Instagram, 10, 2200).unwrap();
    let fb = ReglaRed::nueva(Plataforma::Facebook, 3, 5000).unwrap();
    reglas.guardar(e, m, Formato::Carrusel, &ig).await.unwrap();
    reglas.guardar(e, m, Formato::Carrusel, &fb).await.unwrap();
    // El flyer usa otros topes que el carrusel en la misma red.
    let ig_flyer = ReglaRed::nueva(Plataforma::Instagram, 5, 1500).unwrap();
    reglas.guardar(e, m, Formato::Flyer, &ig_flyer).await.unwrap();

    let cargar = |p, f| reglas.regla(e, m, p, f);
    assert_eq!(
        cargar(Plataforma::Instagram, Formato::Carrusel).await.unwrap(),
        Some(ig)
    );
    assert_eq!(
        cargar(Plataforma::Facebook, Formato::Carrusel).await.unwrap(),
        Some(fb)
    );
    assert_eq!(
        cargar(Plataforma::Instagram, Formato::Flyer).await.unwrap(),
        Some(ig_flyer)
    );
    assert_eq!(
        cargar(Plataforma::Tiktok, Formato::Carrusel).await.unwrap(),
        None,
        "sin regla no hay tope"
    );
    assert_eq!(
        cargar(Plataforma::Instagram, Formato::Imagen).await.unwrap(),
        None
    );
    let otra_marca = MarcaId::desde(Uuid::new_v4());
    assert_eq!(
        reglas
            .regla(e, otra_marca, Plataforma::Instagram, Formato::Carrusel)
            .await
            .unwrap(),
        None
    );
}

#[tokio::test]
async fn guardar_otra_vez_cambia_los_topes_sin_duplicar_y_cero_hashtags_es_valido() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let m = marca(&pool, e).await;
    let reglas = ReglasRedPg::nuevo(pool.clone());
    let inicial = ReglaRed::nueva(Plataforma::Tiktok, 4, 1500).unwrap();
    reglas.guardar(e, m, Formato::Imagen, &inicial).await.unwrap();
    reglas.guardar(e, m, Formato::Imagen, &inicial).await.unwrap();
    let sin_hashtags = ReglaRed::nueva(Plataforma::Tiktok, 0, 900).unwrap();
    reglas
        .guardar(e, m, Formato::Imagen, &sin_hashtags)
        .await
        .unwrap();
    assert_eq!(
        reglas
            .regla(e, m, Plataforma::Tiktok, Formato::Imagen)
            .await
            .unwrap(),
        Some(sin_hashtags)
    );
    let mut tx = transaccion_de(&pool, e).await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM publicaciones.reglas_red")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn rechaza_marcas_ajenas_y_topes_que_no_caben() {
    let Some(pool) = pool_migrado().await else { return };
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let mb = marca(&pool, b).await;
    let reglas = ReglasRedPg::nuevo(pool.clone());
    let regla = ReglaRed::nueva(Plataforma::Instagram, 5, 100).unwrap();
    assert_eq!(
        reglas
            .guardar(a, mb, Formato::Carrusel, &regla)
            .await
            .unwrap_err(),
        ErrorGuardarReglaRed::MarcaNoExiste,
        "la marca de otra empresa"
    );
    let ma = marca(&pool, a).await;
    let enorme = ReglaRed::nueva(Plataforma::Instagram, 40_000, 100).unwrap();
    assert_eq!(
        reglas
            .guardar(a, ma, Formato::Carrusel, &enorme)
            .await
            .unwrap_err(),
        ErrorGuardarReglaRed::TopeFueraDeRango
    );
}

/// La base frena lo que el código no debería mandar: red o formato desconocidos y topes fuera de rango.
#[tokio::test]
async fn la_base_rechaza_redes_formatos_y_topes_invalidos() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let m = marca(&pool, e).await;
    let casos = [
        ("x", "carrusel", 3_i16, 100_i32, "reglas_red_plataforma_valida"),
        ("instagram", "reel", 3, 100, "reglas_red_formato_valido"),
        (
            "instagram",
            "carrusel",
            -1,
            100,
            "reglas_red_hashtags_no_negativos",
        ),
        ("instagram", "carrusel", 3, 0, "reglas_red_caracteres_positivos"),
    ];
    for (plataforma, formato, hashtags, caracteres, restriccion) in casos {
        let mut tx = transaccion_de(&pool, e).await.unwrap();
        let error = sqlx::query(
            "INSERT INTO publicaciones.reglas_red (empresa_id, marca_id, plataforma, formato, max_hashtags, max_caracteres)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(e.valor())
        .bind(m.valor())
        .bind(plataforma)
        .bind(formato)
        .bind(hashtags)
        .bind(caracteres)
        .execute(&mut *tx)
        .await
        .unwrap_err();
        let dice = error.to_string();
        assert!(dice.contains(restriccion), "{restriccion}: {dice}");
    }
}

/// El aislamiento lo hace la política `por_empresa` (regla I-001): sin filtro propio, otra empresa no ve las reglas.
#[tokio::test]
async fn las_reglas_de_una_empresa_no_las_ve_otra() {
    let Some(pool) = pool_migrado().await else { return };
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let ma = marca(&pool, a).await;
    let reglas = ReglasRedPg::nuevo(pool.clone());
    let regla = ReglaRed::nueva(Plataforma::Instagram, 5, 100).unwrap();
    reglas.guardar(a, ma, Formato::Carrusel, &regla).await.unwrap();
    assert_eq!(
        reglas
            .regla(b, ma, Plataforma::Instagram, Formato::Carrusel)
            .await
            .unwrap(),
        None
    );
    let mut tx = transaccion_de(&pool, b).await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM publicaciones.reglas_red")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 0, "B ve reglas de A");
}
