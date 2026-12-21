//! Estadísticas y lista de candidatos de una cuenta sin exponer la integración de Meta.
use crate::{dto::Lista, error::a_http};
use anuncios_api::CuentaAnunciosId;
use anuncios_application::ConsultasPixel;
use axum::{Json, Router, extract::State, routing::get};
use kernel::EmpresaId;
use plataforma::http::{ActorActual, ErrorHttp, RutaValida};
use serde::Serialize;
use std::sync::Arc;
use uuid::Uuid;

/// Añade las dos consultas bajo la sesión que aplica la API.
pub fn rutas_pixel<Q: ConsultasPixel + 'static>(consultas: Arc<Q>) -> Router {
    Router::new()
        .route(
            "/v1/empresas/{empresa_id}/anuncios/cuentas/{cuenta_id}/pixel/lecturas",
            get(lecturas::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/anuncios/cuentas/{cuenta_id}/pixeles",
            get(lista::<Q>),
        )
        .with_state(consultas)
}

#[derive(Serialize)]
struct Hora {
    evento: String,
    hora: i64,
    conteo: i64,
    leido_en: i64,
}

#[derive(Serialize)]
struct Pixel {
    id_meta: String,
    nombre: String,
}

/// Expone los conteos agregados del Pixel predeterminado en segundos Unix.
async fn lecturas<Q: ConsultasPixel>(
    State(q): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, cuenta)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<Lista<Hora>>, ErrorHttp> {
    let filas = q
        .lecturas(&actor, EmpresaId::desde(empresa), CuentaAnunciosId::desde(cuenta))
        .await
        .map_err(a_http)?;
    Ok(Json(Lista {
        datos: filas
            .into_iter()
            .map(|f| Hora {
                evento: f.dato.evento,
                hora: f.dato.hora,
                conteo: f.dato.conteo,
                leido_en: f.leido_en,
            })
            .collect(),
    }))
}

/// Devuelve solo el identificador y el nombre que usa el registro de recursos.
async fn lista<Q: ConsultasPixel>(
    State(q): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, cuenta)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<Lista<Pixel>>, ErrorHttp> {
    let filas = q
        .disponibles(&actor, EmpresaId::desde(empresa), CuentaAnunciosId::desde(cuenta))
        .await
        .map_err(a_http)?;
    Ok(Json(Lista {
        datos: filas
            .into_iter()
            .map(|f| Pixel {
                id_meta: f.id_meta,
                nombre: f.nombre,
            })
            .collect(),
    }))
}
