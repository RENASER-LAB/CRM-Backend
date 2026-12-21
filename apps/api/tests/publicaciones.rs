//! Pruebas HTTP de las publicaciones (spec 012, T9): pedidos reales a la aplicación completa contra PostgreSQL 18 de prueba y
//! un Keycloak de mentira (`comun`). Pedir (202, idempotencia, roles, aislamiento, marca archivada, validación), listar y ver.
//! El trabajador que produce lo pedido se prueba en `agente.rs`.
//!
//! Necesitan `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`. Sin ellas se saltan, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;
mod comun_pub;

use axum::Router;
use axum::http::{Method, StatusCode};
use comun::{app_con, pedir_como};
use comun_pub::{
    Escenario, archivo, cuantos_trabajos, escenario, pedido_imagen, pedir_con_id, publicacion,
    trabajos_con_clave,
};
use plataforma::bd::transaccion_de;
use publicaciones_application::ports::outbound::{
    AvisoDePublicacion, DejarPorAprobar, GuardarArchivoDeLamina, GuardarPublicacion,
};
use publicaciones_outbound::EscrituraPublicacionesPg;
use serde_json::{Value, json};
use uuid::Uuid;

async fn app() -> Option<(Router, sqlx::PgPool)> {
    app_con(comun::keycloak().await).await
}

/// Un id de pedido que no choca con otras pruebas.
fn id_de_pedido(nombre: &str) -> String {
    format!("{nombre}-{}", &Uuid::new_v4().simple().to_string()[..10])
}

/// Pide una publicación como ese token con ese id de pedido.
async fn pedido(app: &Router, token: &str, e: &Escenario, id: &str, cuerpo: Value) -> (StatusCode, Value) {
    pedir_con_id(
        app,
        Some(token),
        Method::POST,
        &e.ruta("/pedidos"),
        Some(cuerpo),
        Some(id),
    )
    .await
}

/// El estado de `GET …/publicaciones/{id}` como ese token.
async fn estado_de_ver(app: &Router, e: &Escenario, token: &str, id: Uuid) -> StatusCode {
    pedir_con_id(
        app,
        Some(token),
        Method::GET,
        &e.ruta(&format!("/{id}")),
        None,
        None,
    )
    .await
    .0
}

/// El cuerpo de un pedido de imagen con los cambios dados.
fn imagen_con(e: &Escenario, cambio: Value) -> Value {
    let mut c = pedido_imagen(e);
    for (k, v) in cambio.as_object().unwrap() {
        c[k] = v.clone();
    }
    c
}

#[tokio::test]
async fn pedir_responde_202_con_el_id_del_trabajo_y_lo_deja_en_la_cola_con_instagram() {
    let Some((app, pool)) = app().await else { return };
    let e = escenario(&app).await;
    let id = id_de_pedido("p");
    let (s, cuerpo) = pedir_con_id(
        &app,
        Some(&e.marketing),
        Method::POST,
        &e.ruta("/pedidos"),
        Some(pedido_imagen(&e)),
        Some(&id),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{cuerpo}");
    let trabajo = cuerpo["trabajo"].as_str().unwrap();
    assert!(Uuid::parse_str(trabajo).is_ok(), "{trabajo}");
    let trabajos = trabajos_con_clave(&pool, e.empresa_id(), &format!("publicacion:{id}")).await;
    assert_eq!(trabajos.len(), 1);
    assert_eq!(trabajos[0].0, "en_cola");
    // Sin red en el pedido: Instagram (decisión del dueño). La entrada guarda quién pidió y qué.
    let entrada: Value = serde_json::from_str(&trabajos[0].2).unwrap();
    assert_eq!(entrada["plataforma"], "instagram");
    assert_eq!(entrada["formato"], "imagen");
    assert_eq!(entrada["marca"], e.marca);
}

/// Issue #53: el id de la publicación que se pide es UUID v7, como los que crea la base con `uuidv7()`: el que reserva la entrada
/// del trabajo no es v4. La versión la lee la propia base. Issue #54: la columna `ia_trabajos.publicacion_id` nace vacía (se
/// llena al entregar), así que la versión se mira solo en la entrada.
#[tokio::test]
async fn el_id_de_la_publicacion_pedida_es_uuid_v7() {
    let Some((app, pool)) = app().await else { return };
    let e = escenario(&app).await;
    let id = id_de_pedido("v7");
    let (s, cuerpo) = pedir_con_id(
        &app,
        Some(&e.marketing),
        Method::POST,
        &e.ruta("/pedidos"),
        Some(pedido_imagen(&e)),
        Some(&id),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{cuerpo}");
    let mut tx = transaccion_de(&pool, e.empresa_id()).await.unwrap();
    let versiones: (Option<Uuid>, i16) = sqlx::query_as(
        "SELECT publicacion_id, uuid_extract_version((entrada->>'publicacion')::uuid)
         FROM ia.ia_trabajos WHERE empresa_id = $1 AND clave = $2",
    )
    .bind(e.empresa_id().valor())
    .bind(format!("publicacion:{id}"))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(versiones, (None, 7));
}

#[tokio::test]
async fn con_una_red_el_pedido_va_a_esa_red() {
    let Some((app, pool)) = app().await else { return };
    let e = escenario(&app).await;
    let id = id_de_pedido("red");
    let mut cuerpo = pedido_imagen(&e);
    cuerpo["plataforma"] = json!("tiktok");
    let (s, r) = pedir_con_id(
        &app,
        Some(&e.admin),
        Method::POST,
        &e.ruta("/pedidos"),
        Some(cuerpo),
        Some(&id),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{r}");
    let trabajos = trabajos_con_clave(&pool, e.empresa_id(), &format!("publicacion:{id}")).await;
    let entrada: Value = serde_json::from_str(&trabajos[0].2).unwrap();
    assert_eq!(entrada["plataforma"], "tiktok");
}

#[tokio::test]
async fn repetir_el_pedido_con_el_mismo_id_devuelve_el_mismo_trabajo_y_no_duplica() {
    let Some((app, pool)) = app().await else { return };
    let e = escenario(&app).await;
    let id = id_de_pedido("idem");
    let (s1, a) = pedido(&app, &e.marketing, &e, &id, pedido_imagen(&e)).await;
    let (s2, b) = pedido(&app, &e.marketing, &e, &id, pedido_imagen(&e)).await;
    assert_eq!((s1, s2), (StatusCode::ACCEPTED, StatusCode::ACCEPTED));
    assert_eq!(a["trabajo"], b["trabajo"], "el mismo trabajo");
    assert_eq!(
        trabajos_con_clave(&pool, e.empresa_id(), &format!("publicacion:{id}"))
            .await
            .len(),
        1
    );
    // Otro id de pedido es otro trabajo.
    let (_, c) = pedido(&app, &e.marketing, &e, &id_de_pedido("idem2"), pedido_imagen(&e)).await;
    assert_ne!(a["trabajo"], c["trabajo"]);
    assert_eq!(cuantos_trabajos(&pool, e.empresa_id()).await, 2);
}

#[tokio::test]
async fn cuatro_roles_piden_y_atencion_al_cliente_recibe_403_sin_encolar_nada() {
    let Some((app, pool)) = app().await else { return };
    let e = escenario(&app).await;
    let (s, r) = pedir_con_id(
        &app,
        Some(&e.atencion),
        Method::POST,
        &e.ruta("/pedidos"),
        Some(pedido_imagen(&e)),
        Some(&id_de_pedido("aten")),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{r}");
    assert_eq!(cuantos_trabajos(&pool, e.empresa_id()).await, 0);
    for token in [&e.admin, &e.marketing] {
        let (s, r) = pedir_con_id(
            &app,
            Some(token),
            Method::POST,
            &e.ruta("/pedidos"),
            Some(pedido_imagen(&e)),
            Some(&id_de_pedido("rol")),
        )
        .await;
        assert_eq!(s, StatusCode::ACCEPTED, "{r}");
    }
}

#[tokio::test]
async fn sin_sesion_es_401() {
    let Some((app, _)) = app().await else { return };
    let e = escenario(&app).await;
    let (s, _) = pedir_con_id(
        &app,
        None,
        Method::POST,
        &e.ruta("/pedidos"),
        Some(pedido_imagen(&e)),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _) = pedir_con_id(&app, None, Method::GET, &e.ruta(""), None, None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn lo_de_otra_empresa_es_404_para_pedir_listar_y_ver() {
    let Some((app, pool)) = app().await else { return };
    let (a, b) = (escenario(&app).await, escenario(&app).await);
    // La persona de B intenta pedir, listar y ver en la empresa de A.
    let (s, r) = pedir_con_id(
        &app,
        Some(&b.marketing),
        Method::POST,
        &a.ruta("/pedidos"),
        Some(pedido_imagen(&a)),
        Some(&id_de_pedido("ajeno")),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "{r}");
    let (s, _) = pedir_con_id(&app, Some(&b.marketing), Method::GET, &a.ruta(""), None, None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = pedir_con_id(
        &app,
        Some(&b.marketing),
        Method::GET,
        &a.ruta(&format!("/{}", Uuid::new_v4())),
        None,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(cuantos_trabajos(&pool, a.empresa_id()).await, 0);
    // Una marca de otra empresa tampoco se ve desde la propia.
    let mut cuerpo = pedido_imagen(&a);
    cuerpo["marca"] = json!(b.marca);
    let (s, _) = pedir_con_id(
        &app,
        Some(&a.marketing),
        Method::POST,
        &a.ruta("/pedidos"),
        Some(cuerpo),
        Some(&id_de_pedido("marca-ajena")),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn una_marca_archivada_no_recibe_pedidos_409() {
    let Some((app, pool)) = app().await else { return };
    let e = escenario(&app).await;
    let (s, r, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::POST,
        &format!("/v1/empresas/{}/marcas/{}/archivar", e.empresa, e.marca),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let (s, r) = pedir_con_id(
        &app,
        Some(&e.marketing),
        Method::POST,
        &e.ruta("/pedidos"),
        Some(pedido_imagen(&e)),
        Some(&id_de_pedido("arch")),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT, "{r}");
    assert_eq!(r["error"]["codigo"], "marca_archivada");
    assert_eq!(cuantos_trabajos(&pool, e.empresa_id()).await, 0);
}

#[tokio::test]
async fn un_pedido_que_no_sirve_se_rechaza_sin_encolar() {
    let Some((app, pool)) = app().await else { return };
    let e = escenario(&app).await;
    let enviar = |cuerpo: Value, id: String| {
        let (app, e) = (&app, &e);
        async move { pedido(app, &e.marketing, e, &id, cuerpo).await }
    };
    // Formato y red que el agente no produce.
    let (s, r) = enviar(imagen_con(&e, json!({"formato": "reel"})), id_de_pedido("f")).await;
    assert_eq!(
        (s, r["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("formato")),
        "{r}"
    );
    let (s, r) = enviar(
        imagen_con(&e, json!({"plataforma": "myspace"})),
        id_de_pedido("r"),
    )
    .await;
    assert_eq!(
        (s, r["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("plataforma")),
        "{r}"
    );
    // Tema vacío, flyer sin evento y láminas en un formato que no las lleva.
    let (s, r) = enviar(imagen_con(&e, json!({"tema": "  "})), id_de_pedido("t")).await;
    assert_eq!(
        (s, r["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("tema")),
        "{r}"
    );
    let (s, r) = enviar(imagen_con(&e, json!({"formato": "flyer"})), id_de_pedido("fl")).await;
    assert_eq!(
        (s, r["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("evento")),
        "{r}"
    );
    let (s, r) = enviar(imagen_con(&e, json!({"laminas": 4})), id_de_pedido("l")).await;
    assert_eq!(
        (s, r["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("laminas")),
        "{r}"
    );
    // Un id de pedido con caracteres de control o demasiado largo.
    let (s, r) = enviar(pedido_imagen(&e), "x".repeat(101)).await;
    assert_eq!(
        (s, r["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("id_pedido")),
        "{r}"
    );
    // Campos desconocidos y marca que no es un uuid: el cuerpo no se puede leer.
    let (s, _) = enviar(imagen_con(&e, json!({"extra": 1})), id_de_pedido("e")).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = enviar(imagen_con(&e, json!({"marca": "no-es-uuid"})), id_de_pedido("m")).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(cuantos_trabajos(&pool, e.empresa_id()).await, 0);
}

#[tokio::test]
async fn un_flyer_con_evento_se_acepta_sin_tema() {
    let Some((app, _)) = app().await else { return };
    let e = escenario(&app).await;
    let cuerpo = json!({"marca": e.marca, "formato": "flyer", "evento": {"titulo": "Taller de precios", "fecha": "2026-12-20"}});
    let (s, r) = pedir_con_id(
        &app,
        Some(&e.admin),
        Method::POST,
        &e.ruta("/pedidos"),
        Some(cuerpo),
        Some(&id_de_pedido("fly")),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{r}");
}

/// Guarda `n` publicaciones en borrador (más nueva al final) y la última la deja por aprobar; devuelve sus ids en el orden
/// en que se crearon.
async fn sembrar(pool: &sqlx::PgPool, e: &Escenario, borradores: usize) -> (Vec<Uuid>, Uuid) {
    let escritura = EscrituraPublicacionesPg::nuevo(pool.clone());
    let mut ids = Vec::new();
    for _ in 0..borradores {
        let nueva = publicacion(pool, e.empresa_id(), e.marca_id(), 2, vec![]).await;
        assert!(escritura.guardar(&nueva).await.unwrap());
        ids.push(nueva.id.valor());
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    let aviso = AvisoDePublicacion {
        codigo: "control_de_calidad".into(),
        mensaje: "La lámina 1 no pasó el control de calidad".into(),
        lamina: Some(1),
    };
    let lista = publicacion(pool, e.empresa_id(), e.marca_id(), 1, vec![aviso]).await;
    assert!(escritura.guardar(&lista).await.unwrap());
    let a = archivo(pool, e.empresa_id()).await;
    escritura
        .asignar(e.empresa_id(), lista.id, 1, a, None)
        .await
        .unwrap();
    escritura
        .dejar_por_aprobar(e.empresa_id(), lista.id, None)
        .await
        .unwrap();
    (ids, lista.id.valor())
}

#[tokio::test]
async fn listar_filtra_por_estado_y_ver_trae_laminas_hashtags_y_avisos() {
    let Some((app, pool)) = app().await else { return };
    let e = escenario(&app).await;
    let (_, por_aprobar) = sembrar(&pool, &e, 2).await;

    let (s, r) = pedir_con_id(
        &app,
        Some(&e.marketing),
        Method::GET,
        &e.ruta("?estado=por_aprobar"),
        None,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let datos = r["datos"].as_array().unwrap();
    assert_eq!(datos.len(), 1);
    assert_eq!(datos[0]["id"], por_aprobar.to_string());
    assert_eq!(
        (datos[0]["estado"].as_str(), datos[0]["laminas"].as_u64()),
        (Some("por_aprobar"), Some(1))
    );
    assert!(r["siguiente"].is_null());
    assert!(
        datos[0]["portada"].is_string(),
        "la portada es el archivo de la primera lámina"
    );

    let (s, todas) = pedir_con_id(&app, Some(&e.admin), Method::GET, &e.ruta(""), None, None).await;
    assert_eq!((s, todas["datos"].as_array().unwrap().len()), (StatusCode::OK, 3));

    let (s, v) = pedir_con_id(
        &app,
        Some(&e.marketing),
        Method::GET,
        &e.ruta(&format!("/{por_aprobar}")),
        None,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        (v["estado"].as_str(), v["formato"].as_str()),
        (Some("por_aprobar"), Some("imagen"))
    );
    assert_eq!(v["laminas"].as_array().unwrap().len(), 1);
    assert_eq!(v["laminas"][0]["orden"], 1);
    assert!(v["laminas"][0]["archivo"].is_string());
    assert_eq!(v["hashtags"][0], "#EscuelaRenaser", "el de la marca va primero");
    assert_eq!(v["avisos"][0]["codigo"], "control_de_calidad");
    assert_eq!(v["avisos"][0]["lamina"], 1);
}

#[tokio::test]
async fn la_lista_pagina_con_cursor_de_la_mas_nueva_a_la_mas_vieja() {
    let Some((app, pool)) = app().await else { return };
    let e = escenario(&app).await;
    let (ids, _) = sembrar(&pool, &e, 3).await; // 3 borradores + 1 por aprobar
    let ruta = e.ruta("?estado=borrador&limite=2");
    let (s, p1) = pedir_con_id(&app, Some(&e.marketing), Method::GET, &ruta, None, None).await;
    assert_eq!(s, StatusCode::OK, "{p1}");
    let orden: Vec<_> = p1["datos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(orden, [ids[2].to_string(), ids[1].to_string()]);
    let cursor = p1["siguiente"].as_str().unwrap().to_owned();
    let (s, p2) = pedir_con_id(
        &app,
        Some(&e.marketing),
        Method::GET,
        &format!("{ruta}&despues={cursor}"),
        None,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{p2}");
    assert_eq!(p2["datos"].as_array().unwrap().len(), 1);
    assert_eq!(p2["datos"][0]["id"], ids[0].to_string());
    assert!(p2["siguiente"].is_null(), "la última página no trae cursor");
}

#[tokio::test]
async fn atencion_no_ve_publicaciones_y_un_id_ajeno_o_inexistente_es_404() {
    let Some((app, pool)) = app().await else { return };
    let (a, b) = (escenario(&app).await, escenario(&app).await);
    let (_, de_a) = sembrar(&pool, &a, 1).await;
    let (_, de_b) = sembrar(&pool, &b, 1).await;
    assert_eq!(
        estado_de_ver(&app, &a, &a.atencion, de_a).await,
        StatusCode::FORBIDDEN
    );
    let (s, _) = pedir_con_id(&app, Some(&a.atencion), Method::GET, &a.ruta(""), None, None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(estado_de_ver(&app, &a, &a.marketing, de_a).await, StatusCode::OK);
    // La publicación de B pedida por la ruta de A no existe para A.
    assert_eq!(
        estado_de_ver(&app, &a, &a.marketing, de_b).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        estado_de_ver(&app, &a, &a.marketing, Uuid::new_v4()).await,
        StatusCode::NOT_FOUND
    );
    // La lista de A no trae las de B.
    let (_, lista) = pedir_con_id(&app, Some(&a.marketing), Method::GET, &a.ruta(""), None, None).await;
    assert!(
        lista["datos"]
            .as_array()
            .unwrap()
            .iter()
            .all(|d| d["id"] != de_b.to_string())
    );
}

#[tokio::test]
async fn parametros_de_la_lista_que_no_sirven_se_rechazan() {
    let Some((app, _)) = app().await else { return };
    let e = escenario(&app).await;
    for (ruta, esperado, campo) in [
        (
            "?estado=volando",
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("estado"),
        ),
        (
            "?despues=cualquier-cosa",
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("despues"),
        ),
        ("?limite=mucho", StatusCode::BAD_REQUEST, None),
        ("?desconocido=1", StatusCode::BAD_REQUEST, None),
    ] {
        let (s, r) = pedir_con_id(&app, Some(&e.marketing), Method::GET, &e.ruta(ruta), None, None).await;
        assert_eq!(s, esperado, "{ruta}: {r}");
        assert_eq!(r["error"]["campo"].as_str(), campo, "{ruta}: {r}");
    }
}

/// Cambia el estado de un trabajo de la cola como lo haría el trabajador (la política `del_trabajador_*` de `ia_trabajos`),
/// dejando coherentes sus columnas: `sets` es lo que cambia (el CHECK exige hora de término en los finales y de espera si espera).
async fn como_el_trabajador(pool: &sqlx::PgPool, trabajo: &str, sets: &str) {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.trabajador', 'ia', true)")
        .execute(&mut *tx)
        .await
        .unwrap();
    let cambio = format!("UPDATE ia.ia_trabajos SET {sets}, actualizado_en = now() WHERE id = $1");
    let tocadas = sqlx::query(sqlx::AssertSqlSafe(cambio))
        .bind(trabajo.parse::<Uuid>().unwrap())
        .execute(&mut *tx)
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(tocadas, 1);
    tx.commit().await.unwrap();
}

/// `GET …/publicaciones/pedidos/{trabajo}` como ese token.
async fn ver_pedido(app: &Router, e: &Escenario, token: &str, trabajo: &str) -> (StatusCode, Value) {
    pedir_con_id(
        app,
        Some(token),
        Method::GET,
        &e.ruta(&format!("/pedidos/{trabajo}")),
        None,
        None,
    )
    .await
}

#[tokio::test]
async fn el_pedido_se_ve_en_cada_estado_con_lo_que_le_toca() {
    let Some((app, pool)) = app().await else { return };
    let e = escenario(&app).await;
    let id = id_de_pedido("estado");
    let (s, aceptado) = pedido(&app, &e.marketing, &e, &id, pedido_imagen(&e)).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{aceptado}");
    let trabajo = aceptado["trabajo"].as_str().unwrap().to_owned();
    let entrada = trabajos_con_clave(&pool, e.empresa_id(), &format!("publicacion:{id}")).await[0]
        .2
        .clone();
    let reservado = serde_json::from_str::<Value>(&entrada).unwrap()["publicacion"]
        .as_str()
        .unwrap()
        .to_owned();

    // Recién pedido: en cola, sin nada más. Y la respuesta no trae la entrada del trabajo.
    let (s, v) = ver_pedido(&app, &e, &e.marketing, &trabajo).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["trabajo"], trabajo);
    assert_eq!(v["estado"], "en_cola");
    assert!(
        v["vuelve_en"].is_null() && v["publicacion"].is_null() && v["motivo"].is_null(),
        "{v}"
    );
    assert!(v["creado_en"].is_string());
    assert!(
        v.get("entrada").is_none() && !v.to_string().contains("Cómo fijar"),
        "{v}"
    );

    como_el_trabajador(
        &pool,
        &trabajo,
        "estado = 'en_curso', arrendado_hasta = now() + interval '10 minutes', intentos = 1",
    )
    .await;
    assert_eq!(
        ver_pedido(&app, &e, &e.marketing, &trabajo).await.1["estado"],
        "en_curso"
    );

    como_el_trabajador(
        &pool,
        &trabajo,
        "estado = 'espera_cupo', arrendado_hasta = NULL, siguiente_intento_en = '2030-01-01T10:00:00Z'",
    )
    .await;
    let (_, v) = ver_pedido(&app, &e, &e.admin, &trabajo).await;
    assert_eq!(v["estado"], "espera_cupo");
    assert_eq!(v["vuelve_en"], "2030-01-01T10:00:00Z");
    assert!(v["publicacion"].is_null() && v["motivo"].is_null(), "{v}");

    como_el_trabajador(
        &pool,
        &trabajo,
        "estado = 'fallido', siguiente_intento_en = NULL, motivo_fallo = 'limite_plan', terminado_en = now()",
    )
    .await;
    let (_, v) = ver_pedido(&app, &e, &e.marketing, &trabajo).await;
    assert_eq!(
        (v["estado"].as_str(), v["motivo"].as_str()),
        (Some("fallido"), Some("limite_plan"))
    );
    assert!(v["vuelve_en"].is_null() && v["publicacion"].is_null(), "{v}");

    // Terminado sin conectar (la entrega todavía no la vinculó): no hay publicación que mostrar.
    como_el_trabajador(&pool, &trabajo, "estado = 'terminado', motivo_fallo = NULL").await;
    let (_, v) = ver_pedido(&app, &e, &e.marketing, &trabajo).await;
    assert_eq!(v["estado"], "terminado");
    assert!(v["publicacion"].is_null(), "{v}");
    // Conectado con la publicación que la entrega creó con el id reservado: la trae.
    let mut nueva = publicacion(&pool, e.empresa_id(), e.marca_id(), 1, vec![]).await;
    nueva.id = publicaciones_application::ports::outbound::PublicacionId::desde(reservado.parse().unwrap());
    assert!(
        EscrituraPublicacionesPg::nuevo(pool.clone())
            .guardar(&nueva)
            .await
            .unwrap()
    );
    como_el_trabajador(&pool, &trabajo, &format!("publicacion_id = '{reservado}'")).await;
    let (_, v) = ver_pedido(&app, &e, &e.marketing, &trabajo).await;
    assert_eq!(
        v["publicacion"], reservado,
        "trae el id de la publicación que quedó por aprobar"
    );
    assert!(v["motivo"].is_null() && v["vuelve_en"].is_null(), "{v}");
}

#[tokio::test]
async fn ver_un_pedido_pide_el_mismo_permiso_que_ver_publicaciones_y_lo_ajeno_es_404() {
    let Some((app, _)) = app().await else { return };
    let (a, b) = (escenario(&app).await, escenario(&app).await);
    let (_, de_a) = pedido(&app, &a.marketing, &a, &id_de_pedido("a"), pedido_imagen(&a)).await;
    let (_, de_b) = pedido(&app, &b.marketing, &b, &id_de_pedido("b"), pedido_imagen(&b)).await;
    let (de_a, de_b) = (
        de_a["trabajo"].as_str().unwrap(),
        de_b["trabajo"].as_str().unwrap(),
    );
    // Atención al cliente no ve pedidos (403); Marketing y el Administrador sí.
    assert_eq!(
        ver_pedido(&app, &a, &a.atencion, de_a).await.0,
        StatusCode::FORBIDDEN
    );
    for token in [&a.marketing, &a.admin] {
        assert_eq!(ver_pedido(&app, &a, token, de_a).await.0, StatusCode::OK);
    }
    // La persona de B no ve ni que existe la empresa de A (404); el pedido de B pedido por la ruta de A no existe para A.
    assert_eq!(
        ver_pedido(&app, &a, &b.marketing, de_a).await.0,
        StatusCode::NOT_FOUND
    );
    let (s, r) = ver_pedido(&app, &a, &a.marketing, de_b).await;
    assert_eq!(s, StatusCode::NOT_FOUND, "{r}");
    assert_eq!(
        ver_pedido(&app, &a, &a.marketing, &Uuid::new_v4().to_string())
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    // El id que no es un uuid y la ausencia de sesión.
    assert!(
        ver_pedido(&app, &a, &a.marketing, "no-es-uuid")
            .await
            .0
            .is_client_error()
    );
    let (s, _) = pedir_con_id(
        &app,
        None,
        Method::GET,
        &a.ruta(&format!("/pedidos/{de_a}")),
        None,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}
