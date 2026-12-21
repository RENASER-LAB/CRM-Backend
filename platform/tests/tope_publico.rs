//! El tope de pedidos a la vez de las rutas públicas que reciben archivos.
#![allow(clippy::unwrap_used)]

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use plataforma::http::con_tope_a_la_vez;
use std::sync::Arc;
use tokio::sync::Notify;
use tower::ServiceExt;

/// Pide `/lenta` y devuelve su estado.
async fn pedir(app: Router) -> StatusCode {
    let req = Request::builder().uri("/lenta").body(Body::empty()).unwrap();
    app.oneshot(req).await.unwrap().status()
}

#[tokio::test]
async fn el_que_no_cabe_recibe_429_y_al_terminar_otro_se_libera_su_lugar() {
    // Seguridad: una ruta pública que recibe archivos no puede llenar la memoria.
    let (entro, sigue) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let (avisa, espera) = (Arc::clone(&entro), Arc::clone(&sigue));
    let lenta = get(move || {
        let (avisa, espera) = (Arc::clone(&avisa), Arc::clone(&espera));
        async move {
            avisa.notify_one();
            espera.notified().await;
        }
    });
    let app = con_tope_a_la_vez(Router::new().route("/lenta", lenta), 1);
    let primera = tokio::spawn(pedir(app.clone()));
    entro.notified().await;
    assert_eq!(pedir(app.clone()).await, StatusCode::TOO_MANY_REQUESTS);
    sigue.notify_one();
    assert_eq!(primera.await.unwrap(), StatusCode::OK);
    sigue.notify_one();
    assert_eq!(pedir(app).await, StatusCode::OK);
}
