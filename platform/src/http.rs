//! HTTP común: el error JSON que ven los clientes, extractores que responden con ese mismo error, las capas de
//! resiliencia, `salud` y `listo`, y el apagado ordenado.

use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{FromRequest, FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use kernel::ErrorAlmacen;
use serde::Serialize;
use serde::de::DeserializeOwned;
use sqlx::PgPool;
use std::time::Duration;
use tower_http::catch_panic::CatchPanicLayer;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

/// Tope del cuerpo de un pedido: las rutas de la fase 1 nunca necesitan más.
const TOPE_CUERPO: usize = 64 * 1024;

/// Error que ve el cliente: un código estable para programar contra él y un mensaje en español. Nunca lleva detalles
/// internos; esos van a las trazas.
#[derive(Debug)]
pub struct ErrorHttp {
    estado: StatusCode,
    codigo: &'static str,
    mensaje: String,
    campo: Option<&'static str>,
}

#[derive(Serialize)]
struct Cuerpo<'a> {
    error: Detalle<'a>,
}

#[derive(Serialize)]
struct Detalle<'a> {
    codigo: &'a str,
    mensaje: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    campo: Option<&'a str>,
}

impl ErrorHttp {
    /// 422: un dato no cumple una regla; `campo` dice cuál.
    pub fn dato_invalido(campo: &'static str, mensaje: impl Into<String>) -> Self {
        Self {
            estado: StatusCode::UNPROCESSABLE_ENTITY,
            codigo: "dato_invalido",
            mensaje: mensaje.into(),
            campo: Some(campo),
        }
    }

    /// 400: el pedido no se puede leer (JSON roto, parámetro con formato malo).
    pub fn pedido_mal_formado(mensaje: impl Into<String>) -> Self {
        Self {
            estado: StatusCode::BAD_REQUEST,
            codigo: "pedido_mal_formado",
            mensaje: mensaje.into(),
            campo: None,
        }
    }

    /// 404: lo pedido no existe (o es de otra empresa, que para quien pregunta es lo mismo).
    pub fn no_existe(mensaje: impl Into<String>) -> Self {
        Self {
            estado: StatusCode::NOT_FOUND,
            codigo: "no_existe",
            mensaje: mensaje.into(),
            campo: None,
        }
    }

    /// 409: choca con lo que ya hay. `codigo` lo distingue: `ya_existe`, `conflicto_version`, `empresa_suspendida`…
    pub fn conflicto(codigo: &'static str, mensaje: impl Into<String>) -> Self {
        Self {
            estado: StatusCode::CONFLICT,
            codigo,
            mensaje: mensaje.into(),
            campo: None,
        }
    }

    /// 503: la base no responde; el cliente puede reintentar.
    pub fn no_disponible() -> Self {
        Self {
            estado: StatusCode::SERVICE_UNAVAILABLE,
            codigo: "no_disponible",
            mensaje: "El servicio no está disponible en este momento. Intenta de nuevo en unos segundos."
                .into(),
            campo: None,
        }
    }

    /// 500: algo falló adentro. El detalle ya se registró en las trazas.
    pub fn interno() -> Self {
        Self {
            estado: StatusCode::INTERNAL_SERVER_ERROR,
            codigo: "interno",
            mensaje: "Ocurrió un error inesperado. Ya quedó registrado.".into(),
            campo: None,
        }
    }

    /// El estado HTTP, para las pruebas.
    pub fn estado(&self) -> StatusCode {
        self.estado
    }
}

impl From<ErrorAlmacen> for ErrorHttp {
    /// «No disponible» pasa como 503; lo interno se registra con su detalle y sale como 500 sin él.
    fn from(e: ErrorAlmacen) -> Self {
        match e {
            ErrorAlmacen::NoDisponible => Self::no_disponible(),
            ErrorAlmacen::Interno(detalle) => {
                tracing::error!(%detalle, "falla del almacén");
                Self::interno()
            }
        }
    }
}

impl IntoResponse for ErrorHttp {
    /// Responde `{"error": {"codigo", "mensaje", "campo"}}` con su estado.
    fn into_response(self) -> Response {
        let cuerpo = Cuerpo {
            error: Detalle {
                codigo: self.codigo,
                mensaje: &self.mensaje,
                campo: self.campo,
            },
        };
        (self.estado, Json(cuerpo)).into_response()
    }
}

/// Cuerpo JSON que, si no se puede leer, responde con [`ErrorHttp`] en vez del error propio de Axum.
pub struct JsonValido<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for JsonValido<T> {
    type Rejection = ErrorHttp;

    /// Lee el cuerpo con `Json` de Axum y traduce su rechazo a 400 con el motivo.
    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        match Json::<T>::from_request(req, state).await {
            Ok(Json(v)) => Ok(Self(v)),
            Err(e) => Err(rechazo_json(e)),
        }
    }
}

/// Parámetros de la consulta (`?estado=…`) que, si no se pueden leer, responden con [`ErrorHttp`].
pub struct ConsultaValida<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequestParts<S> for ConsultaValida<T> {
    type Rejection = ErrorHttp;

    /// Lee la consulta con `Query` de Axum y traduce su rechazo a 400.
    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        match axum::extract::Query::<T>::from_request_parts(parts, state).await {
            Ok(axum::extract::Query(v)) => Ok(Self(v)),
            Err(e) => Err(rechazo_consulta(e)),
        }
    }
}

/// Parámetros de la ruta (`/empresas/{id}`) que, si no se pueden leer, responden con [`ErrorHttp`].
pub struct RutaValida<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned + Send> FromRequestParts<S> for RutaValida<T> {
    type Rejection = ErrorHttp;

    /// Lee la ruta con `Path` de Axum; un id con formato malo es 400.
    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        match axum::extract::Path::<T>::from_request_parts(parts, state).await {
            Ok(axum::extract::Path(v)) => Ok(Self(v)),
            Err(e) => Err(rechazo_ruta(e)),
        }
    }
}

fn rechazo_json(e: JsonRejection) -> ErrorHttp {
    ErrorHttp::pedido_mal_formado(format!("El cuerpo JSON no es válido: {}", e.body_text()))
}

fn rechazo_consulta(e: QueryRejection) -> ErrorHttp {
    ErrorHttp::pedido_mal_formado(format!(
        "Los parámetros de la consulta no son válidos: {}",
        e.body_text()
    ))
}

fn rechazo_ruta(e: PathRejection) -> ErrorHttp {
    ErrorHttp::pedido_mal_formado(format!("La ruta no es válida: {}", e.body_text()))
}

/// Envuelve el router con las capas de resiliencia, de afuera hacia adentro: id de pedido, trazas con ese id, pánicos
/// convertidos en 500 sin detalles, tiempo máximo (503) y tope de cuerpo. [`Router::layer`] aplica la última por fuera.
pub fn con_capas(router: Router, tiempo_pedido: Duration) -> Router {
    router
        .layer(RequestBodyLimitLayer::new(TOPE_CUERPO))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::SERVICE_UNAVAILABLE,
            tiempo_pedido,
        ))
        .layer(CatchPanicLayer::custom(respuesta_a_panico))
        .layer(PropagateRequestIdLayer::x_request_id())
        .layer(TraceLayer::new_for_http())
        .layer(SetRequestIdLayer::x_request_id(MakeRequestUuid))
}

/// Un pánico no tumba el servicio: se registra y el cliente recibe el mismo 500 que cualquier error interno.
fn respuesta_a_panico(_detalle: Box<dyn std::any::Any + Send + 'static>) -> Response {
    tracing::error!("pánico atendiendo un pedido");
    let mut r = ErrorHttp::interno().into_response();
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

/// `GET /salud` responde si el proceso vive; `GET /listo` además comprueba la base con un `SELECT 1`.
pub fn rutas_salud(pool: PgPool) -> Router {
    Router::new()
        .route("/salud", get(|| async { StatusCode::NO_CONTENT }))
        .route("/listo", get(listo))
        .with_state(pool)
}

/// Listo para atender solo si la base contesta: así un balanceador no le manda pedidos a una instancia sin base.
async fn listo(State(pool): State<PgPool>) -> Result<StatusCode, ErrorHttp> {
    sqlx::query("SELECT 1")
        .execute(&pool)
        .await
        .map_err(crate::bd::error_almacen)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Termina cuando llega `Ctrl+C` o `SIGTERM`. Axum deja de aceptar pedidos y espera a que acaben los que están en curso.
pub async fn senal_de_apagado() {
    let ctrl_c = async {
        if let Err(e) = tokio::signal::ctrl_c().await {
            tracing::error!(error = %e, "no se pudo escuchar Ctrl+C");
        }
    };
    #[cfg(unix)]
    let terminar = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(e) => {
                tracing::error!(error = %e, "no se pudo escuchar SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminar = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = terminar => {},
    }
    tracing::info!("apagando: se terminan los pedidos en curso");
}
