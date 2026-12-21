//! Cada traza de un pedido lleva su `x-request-id`. Va en su propio binario de pruebas: `tracing` guarda por proceso
//! si un span está activo, y otra prueba en paralelo sin suscriptor lo dejaría apagado.
#![allow(clippy::unwrap_used)]

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use axum::routing::get;
use plataforma::http::con_capas;
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tower::ServiceExt;

/// Destino de trazas en memoria, para leer lo que se registró.
#[derive(Clone, Default)]
struct Registro(Arc<Mutex<Vec<u8>>>);

impl Write for Registro {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

// Aceptación: 001-R16
#[tokio::test(flavor = "current_thread")]
async fn cada_traza_del_pedido_lleva_su_id_y_tapa_los_codigos_secretos() {
    let registro = Registro::default();
    let destino = registro.clone();
    let suscriptor = tracing_subscriber::fmt()
        .with_writer(move || destino.clone())
        .with_ansi(false)
        .finish();
    let _activo = tracing::subscriber::set_default(suscriptor);
    tracing::callsite::rebuild_interest_cache();
    let app = con_capas(
        Router::new().route(
            "/registra/{codigo}",
            get(|| async { tracing::info!("dentro del pedido") }),
        ),
        Duration::from_secs(5),
    );
    let codigo = "0123456789abcdef".repeat(4);
    let r = app
        .oneshot(
            Request::get(format!("/registra/{codigo}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let id = r.headers()["x-request-id"].to_str().unwrap().to_owned();
    let texto = String::from_utf8(registro.0.lock().unwrap().clone()).unwrap();
    let linea = texto.lines().find(|l| l.contains("dentro del pedido")).unwrap();
    assert!(linea.contains(&format!("id_pedido={id}")), "{linea}");
    // Seguridad: un código secreto en la ruta (la página de pago) no queda en los registros.
    assert!(linea.contains("ruta=/registra/…"), "{linea}");
    assert!(!texto.contains(&codigo), "{texto}");
}
