//! Lo que la pantalla necesita para aprobar una pieza (CRM-Frontend #50): en qué cuentas puede salir y cómo se ve cada lámina. Con la
//! aplicación completa, PostgreSQL de prueba y los archivos en una carpeta temporal.
#![allow(clippy::unwrap_used)]

mod comun;
mod comun_pub;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use comun::{agregar, correo, pedir_como};
use comun_pub::{Escenario, PNG, escenario, imagen_guardada, por_aprobar};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::path::PathBuf;
use std::time::Duration;
use tower::ServiceExt;
use uuid::Uuid;

/// La app con su carpeta de archivos, y la carpeta.
async fn app() -> Option<(Router, PgPool, PathBuf)> {
    let pool = comun::pool_migrado().await?;
    let dir = std::env::temp_dir().join(format!("publicar-{}", Uuid::new_v4()));
    let app = crm_api::aplicacion_con_archivos(
        pool.clone(),
        Duration::from_secs(10),
        comun::keycloak().await,
        Some(dir.clone()),
    )
    .unwrap();
    Some((app, pool, dir))
}

/// Como el Administrador: da de alta un canal y devuelve su id.
async fn canal(app: &Router, e: &Escenario, red: &str, marca: Option<&str>) -> String {
    let cuerpo = json!({"plataforma": red, "nombre": format!("Cuenta {red}"), "id_externo": Uuid::new_v4().to_string(), "marca_id": marca});
    let ruta = format!("/v1/empresas/{}/canales", e.empresa);
    let (s, c, _) = pedir_como(app, Some(&e.admin), Method::POST, &ruta, Some(cuerpo)).await;
    assert_eq!(s, StatusCode::CREATED, "{c}");
    c["id"].as_str().unwrap().to_owned()
}

/// Otra marca de la empresa.
async fn otra_marca(app: &Router, e: &Escenario) -> String {
    let ruta = format!("/v1/empresas/{}/marcas", e.empresa);
    let cuerpo = json!({"nombre": "Kelin", "nombre_corto": "Kelin", "color": "#f0a0ff"});
    let (s, m, _) = pedir_como(app, Some(&e.admin), Method::POST, &ruta, Some(cuerpo)).await;
    assert_eq!(s, StatusCode::CREATED, "{m}");
    m["id"].as_str().unwrap().to_owned()
}

/// Deja a la persona de Marketing viendo solo esa marca.
async fn solo_ve(app: &Router, e: &Escenario, marca: &str) {
    let ruta = format!("/v1/empresas/{}/usuarios/{}/marcas", e.empresa, e.marketing_id);
    let (s, c, _) = pedir_como(
        app,
        Some(&e.admin),
        Method::PUT,
        &ruta,
        Some(json!({"marcas": [marca]})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{c}");
}

/// Las cuentas que ve ese token.
async fn cuentas(app: &Router, token: Option<&str>, e: &Escenario) -> (StatusCode, Value) {
    let (s, c, _) = pedir_como(app, token, Method::GET, &e.ruta("/cuentas"), None).await;
    (s, c)
}

/// La imagen de una lámina: estado, cabeceras y bytes.
async fn imagen(app: &Router, token: Option<&str>, ruta: &str) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut req = Request::get(ruta);
    if let Some(t) = token {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    let r = app
        .clone()
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let (s, h) = (r.status(), r.headers().clone());
    let bytes = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
    (s, h, bytes.to_vec())
}

// Aceptación: 023-R10
#[tokio::test]
async fn marketing_y_coordinacion_ven_donde_puede_salir_una_pieza_y_la_fijan() {
    let Some((app, pool, _)) = app().await else { return };
    let e = escenario(&app).await;
    let ig = canal(&app, &e, "instagram", Some(&e.marca)).await;
    let tt = canal(&app, &e, "tiktok", None).await;
    let c = correo("coordinacion");
    agregar(&app, &e.empresa, &c, "Coordinación de marketing").await;
    let esperadas = json!({"cuentas": [
        {"id": ig, "marca_id": e.marca, "plataforma": "instagram", "nombre": "Cuenta instagram", "conectada": true, "ubicaciones": ["feed", "historia"]},
        {"id": tt, "marca_id": null, "plataforma": "tiktok", "nombre": "Cuenta tiktok", "conectada": true, "ubicaciones": ["feed"]},
    ]});
    for token in [e.marketing.clone(), format!("persona:{c}")] {
        assert_eq!(
            cuentas(&app, Some(&token), &e).await,
            (StatusCode::OK, esperadas.clone())
        );
    }
    // Lo que ofrece `ubicaciones` es justo lo que admite fijar los destinos.
    let p = por_aprobar(
        &pool,
        e.empresa_id(),
        e.marca_id(),
        e.marketing_id.parse().unwrap(),
        1,
    )
    .await;
    for (id, ubicacion, estado) in [
        (&ig, "feed", StatusCode::OK),
        (&ig, "historia", StatusCode::OK),
        (&ig, "reel", StatusCode::UNPROCESSABLE_ENTITY),
        (&tt, "feed", StatusCode::OK),
        (&tt, "historia", StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        let cuerpo = json!({"destinos": [{"canal_id": id, "ubicacion": ubicacion}]});
        let ruta = e.ruta(&format!("/{p}/destinos"));
        let (s, r, _) = pedir_como(&app, Some(&e.marketing), Method::PUT, &ruta, Some(cuerpo)).await;
        assert_eq!(s, estado, "{ubicacion}: {r}");
    }
}

// Aceptación: 023-R1
#[tokio::test]
async fn coordinacion_no_aprueba_una_cuenta_que_no_vio() {
    let Some((app, pool, _)) = app().await else { return };
    let e = escenario(&app).await;
    let ig = canal(&app, &e, "instagram", Some(&e.marca)).await;
    let tt = canal(&app, &e, "tiktok", None).await;
    let p = por_aprobar(
        &pool,
        e.empresa_id(),
        e.marca_id(),
        e.marketing_id.parse().unwrap(),
        1,
    )
    .await;
    let destinos = e.ruta(&format!("/{p}/destinos"));
    let fijar = async |cuentas: &[&String], vistos: Option<Value>| {
        let pedidos: Vec<Value> = cuentas
            .iter()
            .map(|c| json!({"canal_id": c, "ubicacion": "feed"}))
            .collect();
        let mut cuerpo = json!({"destinos": pedidos});
        if let Some(v) = vistos {
            cuerpo["vistos"] = v;
        }
        let (s, c, _) = pedir_como(&app, Some(&e.marketing), Method::PUT, &destinos, Some(cuerpo)).await;
        (s, c)
    };
    // Lo que la pantalla devuelve: los programados, con la hora tal como la dio la API.
    let vistos = |r: &Value| -> Value {
        let programados = r["destinos"].as_array().unwrap().iter();
        programados
            .filter(|d| d["estado"] == "programada")
            .map(|d| json!({"id": d["id"], "programada_para": d["programada_para"]}))
            .collect()
    };
    let (s, abierta) = fijar(&[&ig], None).await;
    assert_eq!(s, StatusCode::OK, "{abierta}");
    // Coordinación abrió la pieza con una cuenta; Marketing suma otra.
    let (s, ahora) = fijar(&[&ig, &tt], Some(vistos(&abierta))).await;
    assert_eq!(s, StatusCode::OK, "{ahora}");
    let aprobar = e.ruta(&format!("/{p}/aprobar"));
    let cuerpo = |v: Value| Some(json!({"vistos": v}));
    let (s, r, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::POST,
        &aprobar,
        cuerpo(vistos(&abierta)),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT, "{r}");
    assert!(r.to_string().contains("destinos_cambiados"), "{r}");
    // Tampoco se guarda encima de lo que otra persona cambió.
    let (s, r) = fijar(&[&ig], Some(vistos(&abierta))).await;
    assert_eq!(s, StatusCode::CONFLICT, "{r}");
    assert!(r.to_string().contains("destinos_cambiados"), "{r}");
    // Al volver a abrirla ve las dos y aprueba.
    let (s, salida, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::GET,
        &e.ruta(&format!("/{p}/salida")),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{salida}");
    assert_eq!(vistos(&salida).as_array().unwrap().len(), 2);
    let (s, r, _) = pedir_como(
        &app,
        Some(&e.admin),
        Method::POST,
        &aprobar,
        cuerpo(vistos(&salida)),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["estado"], "aprobada");
}

// Seguridad: las cuentas de una marca que la persona no ve no aparecen, y sin permiso, sin sesión o de otra empresa no hay lista.
#[tokio::test]
async fn las_cuentas_respetan_las_marcas_el_permiso_y_la_empresa() {
    let Some((app, _, _)) = app().await else { return };
    let e = escenario(&app).await;
    let kelin = otra_marca(&app, &e).await;
    canal(&app, &e, "instagram", Some(&e.marca)).await;
    let de_kelin = canal(&app, &e, "facebook", Some(&kelin)).await;
    let de_todas = canal(&app, &e, "tiktok", None).await;
    solo_ve(&app, &e, &kelin).await;
    let (s, c) = cuentas(&app, Some(&e.marketing), &e).await;
    assert_eq!(s, StatusCode::OK);
    let ids: Vec<&str> = c["cuentas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, [de_kelin.as_str(), de_todas.as_str()]);
    assert!(!c.to_string().contains("id_externo"), "{c}");
    let ajena = escenario(&app).await;
    for (token, estado) in [
        (Some(e.atencion.as_str()), StatusCode::FORBIDDEN),
        (None, StatusCode::UNAUTHORIZED),
        (Some(ajena.admin.as_str()), StatusCode::NOT_FOUND),
    ] {
        assert_eq!(cuentas(&app, token, &e).await.0, estado);
    }
}

// Seguridad: la imagen sale solo a quien ve esa publicación; lo que no existe y lo que no se ve responden lo mismo.
#[tokio::test]
async fn la_imagen_de_una_lamina_se_ve_antes_de_aprobar_y_solo_por_quien_puede() {
    let Some((app, pool, dir)) = app().await else {
        return;
    };
    let e = escenario(&app).await;
    let p = por_aprobar(
        &pool,
        e.empresa_id(),
        e.marca_id(),
        e.marketing_id.parse().unwrap(),
        2,
    )
    .await;
    imagen_guardada(&pool, &dir, e.empresa_id(), p, 1).await;
    let ruta = e.ruta(&format!("/{p}/laminas/1/imagen"));
    let (s, h, bytes) = imagen(&app, Some(&e.marketing), &ruta).await;
    assert_eq!((s, bytes.as_slice()), (StatusCode::OK, PNG.as_slice()));
    assert_eq!(h["content-type"], "image/png");
    assert_eq!(h["x-content-type-options"], "nosniff");
    assert_eq!(h["cache-control"], "private, no-store");

    for (que, resto) in [
        ("una lámina que no tiene", format!("/{p}/laminas/9/imagen")),
        (
            "un orden que no cabe en la base",
            format!("/{p}/laminas/65535/imagen"),
        ),
        (
            "una publicación que no existe",
            format!("/{}/laminas/1/imagen", Uuid::new_v4()),
        ),
    ] {
        assert_eq!(
            imagen(&app, Some(&e.marketing), &e.ruta(&resto)).await.0,
            StatusCode::NOT_FOUND,
            "{que}"
        );
    }
    let ajena = escenario(&app).await;
    assert_eq!(
        imagen(&app, Some(&e.atencion), &ruta).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(imagen(&app, None, &ruta).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(
        imagen(&app, Some(&ajena.admin), &ruta).await.0,
        StatusCode::NOT_FOUND
    );
    // La misma publicación pedida por la empresa ajena, que sí es suya, tampoco aparece.
    let por_la_ajena = ajena.ruta(&format!("/{p}/laminas/1/imagen"));
    assert_eq!(
        imagen(&app, Some(&ajena.admin), &por_la_ajena).await.0,
        StatusCode::NOT_FOUND
    );
    // Marketing deja de ver esa marca: 404, no 403.
    let kelin = otra_marca(&app, &e).await;
    solo_ve(&app, &e, &kelin).await;
    assert_eq!(
        imagen(&app, Some(&e.marketing), &ruta).await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn sin_carpeta_de_archivos_la_imagen_no_esta_disponible() {
    let Some((app, pool)) = comun::app().await else {
        return;
    };
    let e = escenario(&app).await;
    let p = por_aprobar(
        &pool,
        e.empresa_id(),
        e.marca_id(),
        e.marketing_id.parse().unwrap(),
        1,
    )
    .await;
    let ruta = e.ruta(&format!("/{p}/laminas/1/imagen"));
    assert_eq!(
        imagen(&app, Some(&e.marketing), &ruta).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}
