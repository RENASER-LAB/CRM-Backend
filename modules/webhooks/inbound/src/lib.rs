//! Entradas públicas firmadas de Meta y lectura autenticada de errores (024-R31 y R32).

use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Query, State},
    http::{HeaderMap, StatusCode},
    routing::get,
};
use kernel::{EmpresaId, Limite, Pagina};
use plataforma::http::{ActorActual, ConsultaValida, ErrorHttp, RutaValida};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use time::OffsetDateTime;
use uuid::Uuid;
use webhooks_application::{Avisos, ErrorAviso};

/// El cuerpo queda acotado antes de entrar a la verificación de firma.
pub fn rutas_publicas<S: Avisos + 'static>(servicio: Arc<S>) -> Router {
    Router::new()
        .route("/webhooks/meta", get(verificar::<S>).post(recibir::<S>))
        .layer(DefaultBodyLimit::max(1024 * 1024))
        .with_state(servicio)
}

/// Se monta dentro del grupo que exige sesión.
pub fn rutas<S: Avisos + 'static>(servicio: Arc<S>) -> Router {
    Router::new()
        .route("/v1/empresas/{empresa_id}/anuncios/avisos", get(listar::<S>))
        .with_state(servicio)
}

#[derive(Deserialize)]
struct Reto {
    #[serde(rename = "hub.mode")]
    modo: String,
    #[serde(rename = "hub.verify_token")]
    token: String,
    #[serde(rename = "hub.challenge")]
    reto: String,
}

/// Responde en texto plano únicamente el entero validado por el servicio.
async fn verificar<S: Avisos>(
    State(s): State<Arc<S>>,
    consulta: Result<Query<Reto>, axum::extract::rejection::QueryRejection>,
) -> Result<String, StatusCode> {
    let Query(r) = consulta.map_err(|_| StatusCode::FORBIDDEN)?;
    if s.verificar(&r.token, &r.modo, &r.reto) {
        Ok(r.reto)
    } else {
        Err(StatusCode::FORBIDDEN)
    }
}

/// Una sola cabecera y los bytes sin deserializar. El proveedor recibe 200 tras confirmar la escritura.
async fn recibir<S: Avisos>(State(s): State<Arc<S>>, cabeceras: HeaderMap, cuerpo: Bytes) -> StatusCode {
    let firmas = cabeceras.get_all("x-hub-signature-256");
    let mut it = firmas.iter();
    let (Some(firma), None) = (it.next().and_then(|h| h.to_str().ok()), it.next()) else {
        return StatusCode::UNAUTHORIZED;
    };
    match s.recibir(firma, &cuerpo).await {
        Ok(()) => StatusCode::OK,
        Err(ErrorAviso::Firma) => StatusCode::UNAUTHORIZED,
        Err(ErrorAviso::Cuerpo) => StatusCode::BAD_REQUEST,
        Err(_) => StatusCode::SERVICE_UNAVAILABLE,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Filtro {
    con_error: Option<bool>,
    limite: Option<u16>,
    cursor: Option<Uuid>,
}

#[derive(Serialize)]
struct ErrorVisible {
    id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    recibido_en: OffsetDateTime,
    proveedor: String,
    motivo: String,
    intentos: i16,
}

/// Transforma solo los metadatos permitidos por la consulta en una página de errores.
async fn listar<S: Avisos>(
    State(s): State<Arc<S>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(f): ConsultaValida<Filtro>,
) -> Result<Json<Pagina<ErrorVisible, Uuid>>, ErrorHttp> {
    if f.con_error == Some(false) {
        return Err(ErrorHttp::dato_invalido(
            "con_error",
            "Solo se consultan avisos con error.",
        ));
    }
    let pagina = s
        .listar(
            &actor,
            EmpresaId::desde(empresa),
            f.cursor,
            Limite::desde(f.limite),
        )
        .await
        .map_err(|e| match e {
            ErrorAviso::Almacen(a) => ErrorHttp::from(a),
            ErrorAviso::SinPermiso => ErrorHttp::sin_permiso(),
            _ => ErrorHttp::no_existe("Esa empresa no existe."),
        })?;
    Ok(Json(Pagina {
        siguiente: pagina.siguiente,
        datos: pagina
            .datos
            .into_iter()
            .map(|a| ErrorVisible {
                id: a.id,
                recibido_en: a.recibido_en,
                proveedor: a.proveedor,
                motivo: a.motivo,
                intentos: a.intentos,
            })
            .collect(),
    }))
}
