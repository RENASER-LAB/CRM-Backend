//! Escribir, cargar y leer publicaciones contra PostgreSQL 18 de prueba: guardar sin duplicar (también a la vez), asignar las
//! imágenes, dejar por aprobar con las reglas del dominio y leer las vistas con su paginación (spec 012, T6).
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{archivo, carrusel, empresa, marca, pool_migrado};
use kernel::{Limite, MarcasVisibles};
use publicaciones_application::ports::outbound::{
    CargarPublicacion, CursorPublicaciones, DejarPorAprobar, ErrorEnviarAprobacion, ErrorGuardarLamina,
    ErrorGuardarPublicacion, GuardarArchivoDeLamina, GuardarPublicacion, LeerPublicaciones, PublicacionId,
};
use publicaciones_domain::{
    ErrorPublicacion, Estado, Formato, Lamina, Laminas, Plataforma, Proporcion, Publicacion, ReglaLaminas,
    ReglaRed, normalizar_hashtags,
};
use publicaciones_outbound::{EscrituraPublicacionesPg, LecturaPublicacionesPg};
use uuid::Uuid;

#[tokio::test]
async fn guarda_con_laminas_y_hashtags_en_orden_y_lo_carga_igual() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let m = marca(&pool, e).await;
    let escritura = EscrituraPublicacionesPg::nuevo(pool.clone());
    let nueva = carrusel(e, m, 3);
    assert!(escritura.guardar(&nueva).await.unwrap(), "creada");

    let cargada = escritura.cargar(e, nueva.id).await.unwrap().unwrap();
    assert_eq!(cargada.publicacion, nueva.publicacion);
    assert_eq!(
        (cargada.marca, cargada.autor, cargada.campana),
        (m, nueva.autor, None)
    );
    assert!(cargada.archivos.is_empty());
    let tags: Vec<_> = cargada
        .publicacion
        .hashtags()
        .iter()
        .map(|h| h.como_texto())
        .collect();
    assert_eq!(
        tags,
        ["#EscuelaRenaser", "#Precios", "#Gestion"],
        "la marca va primero"
    );
}

#[tokio::test]
async fn guardar_dos_veces_el_mismo_id_no_duplica() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let m = marca(&pool, e).await;
    let escritura = EscrituraPublicacionesPg::nuevo(pool.clone());
    let nueva = carrusel(e, m, 3);
    assert!(escritura.guardar(&nueva).await.unwrap());
    assert!(!escritura.guardar(&nueva).await.unwrap(), "la segunda no crea");
    let (pubs, laminas, tags): (i64, i64, i64) = {
        let mut tx = plataforma::bd::transaccion_de(&pool, e).await.unwrap();
        let fila = sqlx::query_as(
            "SELECT (SELECT count(*) FROM publicaciones.publicaciones),
                    (SELECT count(*) FROM publicaciones.publicacion_laminas),
                    (SELECT count(*) FROM publicaciones.publicacion_hashtags)",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        fila
    };
    assert_eq!((pubs, laminas, tags), (1, 3, 3));
}

#[tokio::test]
async fn dos_pedidos_a_la_vez_con_el_mismo_id_crean_una_sola_publicacion() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let m = marca(&pool, e).await;
    let escritura = EscrituraPublicacionesPg::nuevo(pool.clone());
    let nueva = carrusel(e, m, 3);
    let (a, b) = tokio::join!(escritura.guardar(&nueva), escritura.guardar(&nueva));
    let creadas = [a.unwrap(), b.unwrap()].into_iter().filter(|c| *c).count();
    assert_eq!(creadas, 1, "gana uno");
}

#[tokio::test]
async fn rechaza_lo_que_no_es_un_borrador_sin_imagenes_y_las_marcas_ajenas() {
    let Some(pool) = pool_migrado().await else { return };
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let (ma, mb) = (marca(&pool, a).await, marca(&pool, b).await);
    let escritura = EscrituraPublicacionesPg::nuevo(pool.clone());

    // La marca de otra empresa no vale: la llave compuesta (empresa, marca) lo impide.
    assert_eq!(
        escritura.guardar(&carrusel(a, mb, 3)).await.unwrap_err(),
        ErrorGuardarPublicacion::MarcaNoExiste
    );
    // Una marca que no existe en ninguna.
    let inexistente = kernel::MarcaId::desde(Uuid::new_v4());
    assert_eq!(
        escritura.guardar(&carrusel(a, inexistente, 3)).await.unwrap_err(),
        ErrorGuardarPublicacion::MarcaNoExiste
    );
    // Una empresa que no existe.
    let sin_empresa = kernel::EmpresaId::desde(Uuid::new_v4());
    assert_eq!(
        escritura
            .guardar(&carrusel(sin_empresa, ma, 3))
            .await
            .unwrap_err(),
        ErrorGuardarPublicacion::EmpresaNoExiste
    );
    // Una publicación que ya no es borrador.
    let mut ajena = carrusel(a, ma, 1);
    ajena.publicacion = Publicacion::reconstruir(
        Formato::Carrusel,
        Proporcion::Retrato,
        "T".into(),
        "X".into(),
        ajena.publicacion.hashtags().clone(),
        Laminas::nuevas(vec![Lamina::nueva(1, None).unwrap()]).unwrap(),
        Estado::Aprobada,
    );
    assert_eq!(
        escritura.guardar(&ajena).await.unwrap_err(),
        ErrorGuardarPublicacion::SoloBorrador
    );
    // Una lámina que dice tener imagen sin tener su archivo.
    let mut con_imagen = carrusel(a, ma, 1);
    con_imagen.publicacion = Publicacion::reconstruir(
        Formato::Carrusel,
        Proporcion::Retrato,
        "T".into(),
        "X".into(),
        con_imagen.publicacion.hashtags().clone(),
        Laminas::nuevas(vec![Lamina::nueva(1, None).unwrap().con_archivo()]).unwrap(),
        Estado::Borrador,
    );
    assert_eq!(
        escritura.guardar(&con_imagen).await.unwrap_err(),
        ErrorGuardarPublicacion::LaminasConImagen
    );
}

#[tokio::test]
async fn asigna_la_imagen_a_cada_lamina_y_solo_en_borrador_y_con_archivos_de_la_empresa() {
    let Some(pool) = pool_migrado().await else { return };
    let (e, otra) = (empresa(&pool).await, empresa(&pool).await);
    let m = marca(&pool, e).await;
    let escritura = EscrituraPublicacionesPg::nuevo(pool.clone());
    let nueva = carrusel(e, m, 2);
    escritura.guardar(&nueva).await.unwrap();

    let (a1, a2, ajeno) = (
        archivo(&pool, e).await,
        archivo(&pool, e).await,
        archivo(&pool, otra).await,
    );
    escritura.asignar(e, nueva.id, 1, a1, None).await.unwrap();
    escritura.asignar(e, nueva.id, 1, a1, None).await.unwrap();
    escritura.asignar(e, nueva.id, 1, a2, None).await.unwrap();
    let cargada = escritura.cargar(e, nueva.id).await.unwrap().unwrap();
    assert_eq!(cargada.archivos.len(), 1);
    assert_eq!(
        (cargada.archivos[0].orden, cargada.archivos[0].archivo),
        (1, a2),
        "el reintento reemplaza"
    );
    assert_eq!(cargada.publicacion.laminas().primera_sin_archivo(), Some(2));

    assert_eq!(
        escritura.asignar(e, nueva.id, 2, ajeno, None).await.unwrap_err(),
        ErrorGuardarLamina::ArchivoNoExiste,
        "el archivo de otra empresa"
    );
    assert_eq!(
        escritura.asignar(e, nueva.id, 9, a1, None).await.unwrap_err(),
        ErrorGuardarLamina::NoExiste,
        "lámina inexistente"
    );
    assert_eq!(
        escritura
            .asignar(otra, nueva.id, 1, ajeno, None)
            .await
            .unwrap_err(),
        ErrorGuardarLamina::NoExiste,
        "la publicación es de otra empresa"
    );
    escritura.asignar(e, nueva.id, 2, a1, None).await.unwrap();
    escritura.dejar_por_aprobar(e, nueva.id, None).await.unwrap();
    assert_eq!(
        escritura.asignar(e, nueva.id, 1, a1, None).await.unwrap_err(),
        ErrorGuardarLamina::NoEsBorrador
    );
}

#[tokio::test]
async fn el_dominio_decide_cuando_queda_por_aprobar_y_el_agente_no_pasa_de_ahi() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let m = marca(&pool, e).await;
    let escritura = EscrituraPublicacionesPg::nuevo(pool.clone());
    let lectura = LecturaPublicacionesPg::nuevo(pool.clone());
    let nueva = carrusel(e, m, 2);
    escritura.guardar(&nueva).await.unwrap();

    let sin_imagen = escritura.dejar_por_aprobar(e, nueva.id, None).await.unwrap_err();
    assert_eq!(
        sin_imagen,
        ErrorEnviarAprobacion::Regla(ErrorPublicacion::LaminaSinArchivo { orden: 1 })
    );
    escritura
        .asignar(e, nueva.id, 1, archivo(&pool, e).await, None)
        .await
        .unwrap();
    escritura
        .asignar(e, nueva.id, 2, archivo(&pool, e).await, None)
        .await
        .unwrap();
    escritura.dejar_por_aprobar(e, nueva.id, None).await.unwrap();
    assert_eq!(
        lectura
            .ver(e, nueva.id, &MarcasVisibles::Todas)
            .await
            .unwrap()
            .unwrap()
            .estado,
        Estado::PorAprobar
    );
    assert!(matches!(
        escritura.dejar_por_aprobar(e, nueva.id, None).await.unwrap_err(),
        ErrorEnviarAprobacion::Regla(ErrorPublicacion::TransicionNoPermitida { .. })
    ));
    let inexistente = PublicacionId::desde(Uuid::new_v4());
    assert_eq!(
        escritura
            .dejar_por_aprobar(e, inexistente, None)
            .await
            .unwrap_err(),
        ErrorEnviarAprobacion::NoExiste
    );
}

#[tokio::test]
async fn el_flyer_son_dos_laminas_en_retrato() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let m = marca(&pool, e).await;
    let escritura = EscrituraPublicacionesPg::nuevo(pool.clone());
    let lectura = LecturaPublicacionesPg::nuevo(pool.clone());
    let mut nueva = carrusel(e, m, 2);
    let regla = ReglaRed::nueva(Plataforma::Instagram, 3, 2200).unwrap();
    nueva.publicacion = Publicacion::nueva_borrador(
        Formato::Flyer,
        Proporcion::Retrato,
        "Taller de precios",
        "Sábado 10 am.",
        normalizar_hashtags(None, &["Taller"], &regla),
        Laminas::nuevas(vec![
            Lamina::nueva(1, Some("Feed 4:5")).unwrap(),
            Lamina::nueva(2, Some("Historia 9:16")).unwrap(),
        ])
        .unwrap(),
        &ReglaLaminas::nueva(2, 2).unwrap(),
    )
    .unwrap();
    escritura.guardar(&nueva).await.unwrap();
    let vista = lectura
        .ver(e, nueva.id, &MarcasVisibles::Todas)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (vista.formato.as_str(), vista.proporcion, vista.laminas.len()),
        ("flyer", Proporcion::Retrato, 2)
    );
    assert_eq!(vista.origen, "ia");
}

#[tokio::test]
async fn la_vista_trae_todo_y_la_lista_pagina_por_cursor_con_filtro_de_estado() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let m = marca(&pool, e).await;
    let escritura = EscrituraPublicacionesPg::nuevo(pool.clone());
    let lectura = LecturaPublicacionesPg::nuevo(pool.clone());
    let mut ids = Vec::new();
    for _ in 0..3 {
        let nueva = carrusel(e, m, 2);
        escritura.guardar(&nueva).await.unwrap();
        ids.push(nueva.id);
    }
    let vista = lectura
        .ver(e, ids[0], &MarcasVisibles::Todas)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(vista.titulo, "Cómo fijar tu precio");
    assert_eq!(vista.hashtags, ["#EscuelaRenaser", "#Precios", "#Gestion"]);
    assert_eq!(vista.laminas.iter().map(|l| l.orden).collect::<Vec<_>>(), [1, 2]);
    assert_eq!((vista.estado, vista.marca), (Estado::Borrador, m));

    // Página de 2 (pide 3 filas), luego la siguiente con el cursor de la última que se muestra.
    let p1 = lectura
        .listar(e, &MarcasVisibles::Todas, None, None, Limite::desde(Some(2)))
        .await
        .unwrap();
    assert_eq!(p1.len(), 3, "una fila de más avisa que hay otra página");
    let ultima = &p1[1];
    let cursor = CursorPublicaciones {
        creado_en: ultima.creado_en,
        id: ultima.id,
    };
    let p2 = lectura
        .listar(
            e,
            &MarcasVisibles::Todas,
            None,
            Some(cursor),
            Limite::desde(Some(2)),
        )
        .await
        .unwrap();
    assert_eq!(p2.len(), 1);
    let mut vistos: Vec<_> = p1[..2].iter().chain(&p2).map(|r| r.id).collect();
    vistos.sort();
    let mut esperados = ids.clone();
    esperados.sort();
    assert_eq!(vistos, esperados, "sin repetir ni saltar");
    assert!(
        p1[0].creado_en >= p1[1].creado_en,
        "de la más nueva a la más vieja"
    );
    assert_eq!((p1[0].laminas, p1[0].portada), (2, None));

    // Filtro de estado: ninguna está por aprobar.
    assert!(
        lectura
            .listar(
                e,
                &MarcasVisibles::Todas,
                Some(Estado::PorAprobar),
                None,
                Limite::desde(None)
            )
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        lectura
            .listar(
                e,
                &MarcasVisibles::Todas,
                Some(Estado::Borrador),
                None,
                Limite::desde(None)
            )
            .await
            .unwrap()
            .len(),
        3
    );
}
