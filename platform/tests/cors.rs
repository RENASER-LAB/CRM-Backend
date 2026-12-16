//! CORS de `plataforma::http::con_cors`: el preflight del navegador del frontend se responde aunque la ruta exija sesión,
//! un origen ajeno no recibe permiso y sin orígenes configurados no se abre nada.
// En los ayudantes de prueba, un unwrap que falla es la prueba que falla.
#![allow(clippy::unwrap_used)]

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use axum::middleware::{Next, from_fn};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use plataforma::http::con_cors;
use tower::ServiceExt;

const FRONTEND: &str = "http://localhost:3000";

/// Una ruta que siempre exige sesión (401), como las de /v1.
fn app(origenes: &[&str]) -> Router {
    let exigir = |_: axum::extract::Request, _: Next| async { StatusCode::UNAUTHORIZED.into_response() };
    let rutas = Router::new()
        .route("/v1/empresas", get(|| async { "ok" }))
        .route_layer(from_fn(exigir));
    let origenes: Vec<_> = origenes.iter().map(|o| o.parse().unwrap()).collect();
    con_cors(rutas, &origenes)
}

async fn preflight(app: Router, origen: &str) -> Response {
    let req = Request::builder()
        .method(Method::OPTIONS)
        .uri("/v1/empresas")
        .header(header::ORIGIN, origen)
        .header(header::ACCESS_CONTROL_REQUEST_METHOD, "GET")
        .header(header::ACCESS_CONTROL_REQUEST_HEADERS, "authorization")
        .body(Body::empty())
        .unwrap();
    app.oneshot(req).await.unwrap()
}

fn permitido(r: &Response) -> Option<&str> {
    r.headers()
        .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
        .and_then(|v| v.to_str().ok())
}

// Aceptación: 008-R1 — el preflight de un origen de la lista se responde con permiso y sin pedir sesión.
#[tokio::test]
async fn el_preflight_del_frontend_se_responde_sin_pedir_sesion() {
    let r = preflight(app(&[FRONTEND]), FRONTEND).await;
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(permitido(&r), Some(FRONTEND));
    let cabeceras = r
        .headers()
        .get(header::ACCESS_CONTROL_ALLOW_HEADERS)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(cabeceras.contains("authorization"));
}

// Aceptación: 008-R2 — un origen fuera de la lista no recibe permiso.
// Seguridad: un origen que no está en la lista no recibe permiso del navegador.
#[tokio::test]
async fn un_origen_ajeno_no_recibe_permiso() {
    let r = preflight(app(&[FRONTEND]), "http://malicioso.example").await;
    assert_eq!(permitido(&r), None);
}

// Seguridad: «*» nunca abre la API, aunque llegue sin pasar por la configuración.
#[tokio::test]
async fn un_comodin_no_abre_la_api_ni_entra_en_panico() {
    let r = preflight(app(&["*"]), "http://cualquiera.example").await;
    assert_eq!(permitido(&r), None);
}

// Seguridad: un «*» mezclado con un origen válido deja solo el válido.
#[tokio::test]
async fn un_comodin_mezclado_deja_solo_el_origen_valido() {
    let r = preflight(app(&["*", FRONTEND]), FRONTEND).await;
    assert_eq!(permitido(&r), Some(FRONTEND));
    let r = preflight(app(&["*", FRONTEND]), "http://cualquiera.example").await;
    assert_eq!(permitido(&r), None);
}

// Seguridad: solo los métodos que usa la API; ni DELETE ni PUT.
#[tokio::test]
async fn el_preflight_solo_permite_los_metodos_de_la_api() {
    let r = preflight(app(&[FRONTEND]), FRONTEND).await;
    let metodos = r.headers()[header::ACCESS_CONTROL_ALLOW_METHODS]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(
        ["GET", "POST", "PATCH"].iter().all(|m| metodos.contains(m)),
        "{metodos}"
    );
    assert!(
        !metodos.contains("DELETE") && !metodos.contains("PUT"),
        "{metodos}"
    );
}

// Aceptación: 008-R2 — sin la variable, ningún origen recibe permiso.
// Seguridad: sin CRM_ORIGENES_CORS no se abre nada (se niega por defecto).
#[tokio::test]
async fn sin_origenes_configurados_no_hay_cors() {
    let r = preflight(app(&[]), FRONTEND).await;
    assert_eq!(permitido(&r), None);
}

// Aceptación: 008-R3 — el navegador puede leer `Location` y `x-request-id`.
#[tokio::test]
async fn una_respuesta_deja_leer_location_y_el_id_del_pedido() {
    let req = Request::builder()
        .uri("/v1/empresas")
        .header(header::ORIGIN, FRONTEND)
        .body(Body::empty())
        .unwrap();
    let r = app(&[FRONTEND]).oneshot(req).await.unwrap();
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED, "CORS no salta la sesión");
    assert_eq!(permitido(&r), Some(FRONTEND));
    let expuestas = r
        .headers()
        .get(header::ACCESS_CONTROL_EXPOSE_HEADERS)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(expuestas.contains("location") && expuestas.contains("x-request-id"));
}
