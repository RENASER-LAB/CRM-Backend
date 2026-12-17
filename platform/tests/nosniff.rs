//! Toda respuesta lleva `X-Content-Type-Options: nosniff` (issue #8, spec 005 requisito 7): la buena, los errores del servicio, los
//! que pone una capa (tiempo, tope de cuerpo, pánico, JSON roto), el 404, el 405 y el preflight de CORS. Con un router de mentira.
// La ruta «explota» entra en pánico a propósito: es lo que se prueba.
#![allow(clippy::unwrap_used, clippy::panic)]

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, header};
use axum::response::Response;
use axum::routing::{get, post};
use plataforma::http::{JsonValido, con_capas, con_cors};
use serde_json::Value;
use std::time::Duration;
use tower::ServiceExt;

/// Un router con una ruta buena, una lenta, una que explota y una que pide JSON, con las capas del servicio y, si `con_cors`, el CORS
/// del frontend por fuera, igual que lo arma `apps/api` (sin orígenes configurados no hay CORS: ahí la cabecera la pone solo `con_capas`).
fn app(con_cors_fuera: bool) -> Router {
    let rutas = Router::new()
        .route("/ok", get(|| async { "ok" }))
        .route(
            "/lento",
            get(|| async { tokio::time::sleep(Duration::from_secs(5)).await }),
        )
        .route("/explota", get(|| async { std::panic::panic_any("boom") }))
        .route(
            "/eco",
            post(|JsonValido(v): JsonValido<Value>| async move { axum::Json(v) }),
        );
    let rutas = con_capas(rutas, Duration::from_millis(100));
    if con_cors_fuera {
        con_cors(rutas, &["http://localhost:3000".parse().unwrap()])
    } else {
        rutas
    }
}

/// La cabecera `x-content-type-options` de la respuesta, si la lleva.
fn cabecera(r: &Response) -> Option<&str> {
    r.headers()
        .get(header::X_CONTENT_TYPE_OPTIONS)
        .and_then(|v| v.to_str().ok())
}

// Aceptación: 005-R7
// Seguridad: sin `nosniff` un navegador puede adivinar el tipo de una respuesta; ninguna respuesta se queda sin la cabecera.
#[tokio::test]
async fn toda_respuesta_lleva_nosniff_tambien_los_errores_el_404_y_el_preflight() {
    // Con CORS por fuera y sin él: la capa de `con_capas` tiene que bastar por sí sola, y el preflight (que CORS responde sin llegar
    // a las rutas) lo cubre la de `con_cors`.
    for con_cors_fuera in [false, true] {
        comprobar(con_cors_fuera).await;
    }
}

/// Pide cada caso contra [`app`] y exige la cabecera. El preflight solo existe si hay CORS.
async fn comprobar(con_cors_fuera: bool) {
    let mut pedidos = vec![
        ("buena", Request::get("/ok").body(Body::empty()).unwrap()),
        ("404", Request::get("/no-existe").body(Body::empty()).unwrap()),
        ("405", Request::delete("/ok").body(Body::empty()).unwrap()),
        (
            "tiempo agotado",
            Request::get("/lento").body(Body::empty()).unwrap(),
        ),
        ("pánico", Request::get("/explota").body(Body::empty()).unwrap()),
        (
            "415 sin content-type",
            Request::post("/eco").body(Body::from("{}")).unwrap(),
        ),
        (
            "400 json roto",
            Request::post("/eco")
                .header("content-type", "application/json")
                .body(Body::from("{roto"))
                .unwrap(),
        ),
        (
            "413 cuerpo grande",
            Request::post("/eco")
                .header("content-type", "application/json")
                .body(Body::from(format!("\"{}\"", "x".repeat(70 * 1024))))
                .unwrap(),
        ),
    ];
    if con_cors_fuera {
        pedidos.push((
            "preflight de CORS",
            Request::builder()
                .method(Method::OPTIONS)
                .uri("/ok")
                .header(header::ORIGIN, "http://localhost:3000")
                .header(header::ACCESS_CONTROL_REQUEST_METHOD, "GET")
                .body(Body::empty())
                .unwrap(),
        ));
    }
    for (que, pedido) in pedidos {
        let r = app(con_cors_fuera).oneshot(pedido).await.unwrap();
        assert_eq!(
            cabecera(&r),
            Some("nosniff"),
            "{que} ({}, con CORS: {con_cors_fuera})",
            r.status()
        );
    }
}
