//! Pruebas de las capas de resiliencia con un router de mentira: el tiempo máximo, el tope de cuerpo, un pánico y un
//! JSON roto responden con el error JSON estable, sin detalles internos. Las trazas se prueban en `trazas.rs`.
// La ruta «explota» entra en pánico a propósito: es lo que se prueba.
#![allow(clippy::unwrap_used, clippy::panic)]

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::{get, post};
use plataforma::http::{JsonValido, con_capas};
use serde_json::Value;
use std::time::Duration;
use tower::ServiceExt;

fn app() -> Router {
    let rutas = Router::new()
        .route(
            "/lento",
            get(|| async { tokio::time::sleep(Duration::from_secs(5)).await }),
        )
        .route(
            "/eco",
            post(|JsonValido(v): JsonValido<Value>| async move { axum::Json(v) }),
        )
        .route("/explota", get(|| async { std::panic::panic_any("boom") }));
    con_capas(rutas, Duration::from_millis(100))
}

async fn pedir(req: Request<Body>) -> (StatusCode, Value) {
    let r = app().oneshot(req).await.unwrap();
    let estado = r.status();
    let cuerpo = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
    (estado, serde_json::from_slice(&cuerpo).unwrap_or(Value::Null))
}

fn json(ruta: &str, cuerpo: String) -> Request<Body> {
    Request::post(ruta)
        .header("content-type", "application/json")
        .body(Body::from(cuerpo))
        .unwrap()
}

// Aceptación: 001-R16
// Seguridad: un pedido lento no retiene al servicio: se corta por tiempo.
#[tokio::test]
async fn el_pedido_que_tarda_se_corta_con_503_en_json() {
    let (s, e) = pedir(Request::get("/lento").body(Body::empty()).unwrap()).await;
    assert_eq!(
        (s, e["error"]["codigo"].as_str()),
        (StatusCode::SERVICE_UNAVAILABLE, Some("tiempo_agotado"))
    );
}

// Seguridad: un cuerpo demasiado grande se rechaza.
#[tokio::test]
async fn el_cuerpo_demasiado_grande_es_413_en_json() {
    let grande = format!("\"{}\"", "x".repeat(70 * 1024));
    let (s, e) = pedir(json("/eco", grande)).await;
    assert_eq!(
        (s, e["error"]["codigo"].as_str()),
        (StatusCode::PAYLOAD_TOO_LARGE, Some("demasiado_grande"))
    );
}

// Seguridad: el error no filtra detalles internos.
#[tokio::test]
async fn el_json_roto_es_400_con_mensaje_en_espanol_sin_detalles_de_serde() {
    let (s, e) = pedir(json("/eco", "{roto".into())).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let mensaje = e["error"]["mensaje"].as_str().unwrap();
    assert!(mensaje.starts_with("El cuerpo no es un JSON válido"), "{mensaje}");
    assert!(
        !mensaje.contains("line") && !mensaje.contains("column"),
        "{mensaje}"
    );
}

#[tokio::test]
async fn sin_content_type_es_415() {
    let req = Request::post("/eco").body(Body::from("{}")).unwrap();
    assert_eq!(pedir(req).await.0, StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

// Seguridad: un pánico no filtra detalles internos.
#[tokio::test]
async fn un_panico_es_500_sin_detalles() {
    let (s, e) = pedir(Request::get("/explota").body(Body::empty()).unwrap()).await;
    assert_eq!(
        (s, e["error"]["codigo"].as_str()),
        (StatusCode::INTERNAL_SERVER_ERROR, Some("interno"))
    );
    assert!(!e.to_string().contains("boom"));
}
