//! Las lecturas de Studios en PostgreSQL: solo se ve lo de las marcas visibles y de la propia empresa; el video solo cuenta en
//! revisión o lista; el perfil de una marca ajena no aparece.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod comun_pg;

use comun_pg::{auditoria, empresa, guardada, marca, material, pool_migrado, produccion};
use kernel::{Limite, MarcasVisibles};
use studios_application::ports::outbound::{
    BuscarProduccion, EscribirProducciones, LeerMateriales, LeerPerfiles, LeerProducciones,
};
use studios_outbound::{EscrituraProduccionesPg, LecturaStudiosPg};

#[tokio::test]
async fn una_marca_no_ve_las_producciones_ni_los_materiales_ni_el_perfil_de_otra() {
    // Aceptación: 041-R2
    // Seguridad: aislamiento entre marcas y entre empresas
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let (m1, m2) = (marca(&pool, e).await, marca(&pool, e).await);
    let id1 = guardada(&pool, e, m1).await;
    let id2 = guardada(&pool, e, m2).await;
    let lectura = LecturaStudiosPg::nuevo(pool.clone());
    let solo_m1 = MarcasVisibles::Solo(vec![m1]);
    assert!(lectura.ver(e, id1, &solo_m1).await.unwrap().is_some());
    assert!(
        lectura.ver(e, id2, &solo_m1).await.unwrap().is_none(),
        "la marca ajena no existe para quien no la ve"
    );
    let lista = LeerProducciones::listar(&lectura, e, &solo_m1, None, None, Limite::desde(Some(10)))
        .await
        .unwrap();
    assert_eq!(lista.iter().map(|r| r.id).collect::<Vec<_>>(), vec![id1]);
    let todas = LeerProducciones::listar(
        &lectura,
        e,
        &MarcasVisibles::Todas,
        None,
        None,
        Limite::desde(Some(10)),
    )
    .await
    .unwrap();
    assert_eq!(todas.len(), 2);
    let materiales = LeerMateriales::listar(&lectura, e, &solo_m1, None, Limite::desde(Some(10)))
        .await
        .unwrap();
    assert!(materiales.iter().all(|m| m.marca == m1) && materiales.len() == 1);
    assert!(lectura.perfil(e, m2, &solo_m1).await.unwrap().is_none());
    assert_eq!(lectura.perfil(e, m1, &solo_m1).await.unwrap().unwrap().version, 0);
    // Otra empresa, aunque vea todas las marcas, no ve nada.
    let otra = empresa(&pool).await;
    assert!(
        lectura
            .ver(otra, id1, &MarcasVisibles::Todas)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn el_video_solo_se_ofrece_en_revision_o_lista_y_de_una_marca_visible() {
    // Aceptación: 041-R3
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let m = marca(&pool, e).await;
    let mat = material(&pool, e, m).await;
    let repo = EscrituraProduccionesPg::nuevo(pool.clone());
    let id = repo
        .crear(&produccion(e, m, "c", vec![mat]), &auditoria())
        .await
        .unwrap()
        .id()
        .unwrap();
    let lectura = LecturaStudiosPg::nuevo(pool.clone());
    assert!(
        lectura
            .ruta_video(e, id, &MarcasVisibles::Todas)
            .await
            .unwrap()
            .is_none(),
        "pendiente: sin video"
    );
    // El trabajador la deja en revisión con su video (se arma con el dominio y la escritura de cambios).
    let mut p = repo.buscar(e, id).await.unwrap().unwrap();
    let g = p.guardada().clone();
    p = studios_domain::Produccion::restaurar(studios_domain::ProduccionGuardada {
        estado: studios_domain::Estado::Procesando,
        ..g
    });
    p.enviar_a_revision("e/p/1.mp4".into()).unwrap();
    repo.cambiar(&p, p.version(), None, &auditoria()).await.unwrap();
    assert_eq!(
        lectura
            .ruta_video(e, id, &MarcasVisibles::Todas)
            .await
            .unwrap()
            .as_deref(),
        Some("e/p/1.mp4")
    );
    assert!(
        lectura
            .ruta_video(e, id, &MarcasVisibles::Solo(vec![]))
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        lectura
            .ver(e, id, &MarcasVisibles::Todas)
            .await
            .unwrap()
            .unwrap()
            .tiene_video
    );
}
