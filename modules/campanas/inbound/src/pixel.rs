//! Actualización manual del Pixel de la campaña con la sesión de la empresa.
use crate::error::a_http;
use axum::{Json, Router, extract::State, routing::post};
use campanas_application::ActualizarPixel;
use kernel::{CampanaId, EmpresaId};
use plataforma::http::{ActorActual, ErrorHttp, RutaValida};
use serde::Serialize;
use std::sync::Arc;
use uuid::Uuid;

/// La API monta el comando dentro del grupo protegido.
pub fn rutas_pixel<P: ActualizarPixel + 'static>(servicio: Arc<P>, habilitado: bool) -> Router {
    let rutas = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/pixel/actualizar",
            post(actualizar::<P>),
        )
        .with_state(servicio);
    if habilitado {
        rutas
    } else {
        rutas.route_layer(axum::middleware::from_fn(apagado))
    }
}

/// Sin simulador no se reserva el Pixel ni se valida la página a partir de lecturas anteriores.
async fn apagado(_: axum::extract::Request, _: axum::middleware::Next) -> ErrorHttp {
    ErrorHttp::no_disponible()
}

#[derive(Serialize)]
struct Lectura {
    estado: &'static str,
    comprobado: bool,
}

/// Devuelve el estado del intento sin el motivo privado de la integración.
async fn actualizar<P: ActualizarPixel>(
    State(s): State<Arc<P>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, campana)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<Lectura>, ErrorHttp> {
    let r = s
        .manual(&actor, EmpresaId::desde(empresa), CampanaId::desde(campana))
        .await
        .map_err(a_http)?;
    Ok(Json(Lectura {
        estado: r.estado,
        comprobado: r.comprobado,
    }))
}
