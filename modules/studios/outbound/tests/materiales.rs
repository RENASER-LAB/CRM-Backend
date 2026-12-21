//! Materiales, transcripciones, planes y perfiles en PostgreSQL: el mismo archivo una sola vez, la transcripción una sola vez,
//! los planes con número creciente y el perfil con versión.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod comun_pg;

use comun_pg::{auditoria, empresa, marca, material, pool_migrado, produccion};
use studios_application::ports::outbound::{
    Cambio, EscribirProducciones, GuardarPerfil, Materiales, PlanGuardado, Planes, Registrado,
    Transcripciones,
};
use studios_domain::{Corte, DatosMaterial, Material, Palabra, PerfilMarca, RutaRelativa};
use studios_outbound::{EscrituraProduccionesPg, MaterialesPg, PerfilesPg, PlanesPg};
use uuid::Uuid;

#[tokio::test]
async fn el_mismo_archivo_no_se_registra_dos_veces_en_una_empresa() {
    // Aceptación: 041-R4
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let m = marca(&pool, e).await;
    let repo = MaterialesPg::nuevo(pool.clone());
    let nuevo = |ruta: &str| {
        Material::nuevo(DatosMaterial {
            id: Uuid::now_v7(),
            empresa: e,
            marca: m,
            ruta: RutaRelativa::nueva(ruta).unwrap(),
            huella: "ab".repeat(32),
            duracion_ms: 10_000,
            con_permiso_uso: true,
            permiso_vence_en: None,
            registrado_por: comun_pg::PERSONA,
        })
        .unwrap()
    };
    let primero = nuevo("a/uno.mp4");
    assert_eq!(
        repo.registrar(&primero, &auditoria()).await.unwrap(),
        Registrado::Nuevo
    );
    // Otro nombre, mismo contenido (misma huella): devuelve el que ya existía.
    let repetido = repo.registrar(&nuevo("b/copia.mp4"), &auditoria()).await.unwrap();
    assert_eq!(repetido, Registrado::YaExistia(primero.id()));
    assert_eq!(repo.por_ids(e, &[primero.id()]).await.unwrap().len(), 1);
    // Otra empresa no ve el material.
    let otra = empresa(&pool).await;
    assert!(repo.por_ids(otra, &[primero.id()]).await.unwrap().is_empty());
}

#[tokio::test]
async fn el_mismo_archivo_en_otra_marca_no_devuelve_nada_del_material_de_la_primera() {
    // Aceptación: 041-R4
    // Seguridad: quien registra un archivo ya registrado en otra marca no recibe su id ni su existencia
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let (m1, m2) = (marca(&pool, e).await, marca(&pool, e).await);
    let repo = MaterialesPg::nuevo(pool.clone());
    let con = |marca, ruta: &str| {
        Material::nuevo(DatosMaterial {
            id: Uuid::now_v7(),
            empresa: e,
            marca,
            ruta: RutaRelativa::nueva(ruta).unwrap(),
            huella: "cd".repeat(32),
            duracion_ms: 10_000,
            con_permiso_uso: true,
            permiso_vence_en: None,
            registrado_por: comun_pg::PERSONA,
        })
        .unwrap()
    };
    assert_eq!(
        repo.registrar(&con(m1, "a.mp4"), &auditoria()).await.unwrap(),
        Registrado::Nuevo
    );
    assert_eq!(
        repo.registrar(&con(m2, "b.mp4"), &auditoria()).await.unwrap(),
        Registrado::EnOtraMarca
    );
}

#[tokio::test]
async fn la_transcripcion_se_guarda_una_sola_vez() {
    // Aceptación: 041-R6
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let m = marca(&pool, e).await;
    let mat = material(&pool, e, m).await;
    let repo = MaterialesPg::nuevo(pool.clone());
    assert!(repo.de_material(e, mat).await.unwrap().is_none());
    let primera = vec![Palabra {
        texto: "hola".into(),
        inicio_ms: 0,
        fin_ms: 400,
    }];
    repo.guardar(e, mat, &primera).await.unwrap();
    let otra = vec![Palabra {
        texto: "adiós".into(),
        inicio_ms: 0,
        fin_ms: 500,
    }];
    repo.guardar(e, mat, &otra).await.unwrap();
    assert_eq!(
        repo.de_material(e, mat).await.unwrap(),
        Some(primera),
        "la segunda no pisa a la primera"
    );
}

#[tokio::test]
async fn los_planes_llevan_numero_creciente_y_se_recupera_el_ultimo() {
    // Aceptación: 041-R11
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let m = marca(&pool, e).await;
    let mat = material(&pool, e, m).await;
    let id = EscrituraProduccionesPg::nuevo(pool.clone())
        .crear(&produccion(e, m, "c", vec![mat]), &auditoria())
        .await
        .unwrap()
        .id()
        .unwrap();
    let planes = PlanesPg::nuevo(pool.clone());
    assert!(planes.ultimo(e, id).await.unwrap().is_none());
    let plan = |resultado, problemas: Vec<String>| PlanGuardado {
        titulo: "Título".into(),
        cortes: vec![Corte {
            material: mat,
            inicio_ms: 0,
            fin_ms: 5000,
            es_gancho: true,
        }],
        con_subtitulos: true,
        resultado,
        problemas,
    };
    let primero = plan("plan_aprobado", vec![]);
    assert_eq!(planes.guardar(e, id, &primero).await.unwrap(), 1);
    assert_eq!(planes.ultimo(e, id).await.unwrap(), Some((1, primero.clone())));
    // Un plan inválido o un control fallido tiene número, pero no es el plan que se retoma: solo cuenta el aprobado.
    let segundo = plan("control_fallido", vec!["sin audio".into()]);
    assert_eq!(planes.guardar(e, id, &segundo).await.unwrap(), 2);
    let invalido = plan("plan_invalido", vec!["dura poco".into()]);
    assert_eq!(planes.guardar(e, id, &invalido).await.unwrap(), 3);
    assert_eq!(
        planes.ultimo(e, id).await.unwrap(),
        Some((1, primero)),
        "el último APROBADO, no la última fila"
    );
    let tercero = plan("plan_aprobado", vec![]);
    assert_eq!(planes.guardar(e, id, &tercero).await.unwrap(), 4);
    assert_eq!(planes.ultimo(e, id).await.unwrap(), Some((4, tercero)));
}

#[tokio::test]
async fn el_perfil_de_marca_cambia_solo_con_la_version_leida() {
    // Aceptación: 041-R12
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let m = marca(&pool, e).await;
    let repo = PerfilesPg::nuevo(pool.clone());
    assert_eq!(repo.leer(e, m).await.unwrap(), (PerfilMarca::default(), 0));
    let perfil = PerfilMarca::nuevo("jóvenes", "cercana", "azul", "Inter", "", "").unwrap();
    assert_eq!(
        repo.guardar(e, m, &perfil, 0, &auditoria()).await.unwrap(),
        Cambio::Hecho
    );
    // Quien también leyó la versión 0 ya no puede crear encima.
    assert_eq!(
        repo.guardar(e, m, &perfil, 0, &auditoria()).await.unwrap(),
        Cambio::Conflicto
    );
    let nuevo = PerfilMarca::nuevo("adultos", "cercana", "azul", "Inter", "", "").unwrap();
    assert_eq!(
        repo.guardar(e, m, &nuevo, 1, &auditoria()).await.unwrap(),
        Cambio::Hecho
    );
    assert_eq!(
        repo.guardar(e, m, &perfil, 1, &auditoria()).await.unwrap(),
        Cambio::Conflicto
    );
    assert_eq!(repo.leer(e, m).await.unwrap(), (nuevo, 2));
}
