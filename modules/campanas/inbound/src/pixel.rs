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
pub fn rutas_pixel<P: ActualizarPixel + 'static>(servicio: Arc<P>) -> Router {
    Router::new()
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/pixel/actualizar",
            post(actualizar::<P>),
        )
        .with_state(servicio)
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
