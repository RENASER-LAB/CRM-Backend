//! HTTP común: el error JSON que ven los clientes, extractores que responden con ese mismo error, las capas de
//! resiliencia, `salud` y `listo`, y el apagado ordenado.

use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{DefaultBodyLimit, FromRequest, FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderName, HeaderValue, Method, StatusCode, header};
use axum::middleware::{Next, from_fn};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use kernel::ErrorAlmacen;
use serde::Serialize;
use serde::de::DeserializeOwned;
use sqlx::PgPool;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;
use tower_http::LatencyUnit;
use tower_http::catch_panic::CatchPanicLayer;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::{DefaultOnResponse, TraceLayer};
use tracing::Level;
use uuid::Uuid;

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
    existente: Option<Uuid>,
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
    /// El id de lo que ya existe y causó el conflicto (409), para que el cliente vaya a él.
    #[serde(skip_serializing_if = "Option::is_none")]
    existente: Option<Uuid>,
}

impl ErrorHttp {
    /// 422: un dato no cumple una regla; `campo` dice cuál.
    pub fn dato_invalido(campo: &'static str, mensaje: impl Into<String>) -> Self {
        Self {
            estado: StatusCode::UNPROCESSABLE_ENTITY,
            codigo: "dato_invalido",
            mensaje: mensaje.into(),
            campo: Some(campo),
            existente: None,
        }
    }

    /// 422: el pedido se entiende, pero una regla del negocio lo impide. `codigo` dice cuál (`rol_protegido`…); a
    /// diferencia de [`ErrorHttp::dato_invalido`], no es un dato mal escrito.
    pub fn regla_no_cumplida(codigo: &'static str, mensaje: impl Into<String>) -> Self {
        Self {
            estado: StatusCode::UNPROCESSABLE_ENTITY,
            codigo,
            mensaje: mensaje.into(),
            campo: None,
            existente: None,
        }
    }

    /// 400: el pedido no se puede leer (JSON roto, parámetro con formato malo).
    pub fn pedido_mal_formado(mensaje: impl Into<String>) -> Self {
        Self {
            estado: StatusCode::BAD_REQUEST,
            codigo: "pedido_mal_formado",
            mensaje: mensaje.into(),
            campo: None,
            existente: None,
        }
    }

    /// 413: el cuerpo pasa el tope de [`TOPE_CUERPO`].
    pub fn demasiado_grande() -> Self {
        Self {
            estado: StatusCode::PAYLOAD_TOO_LARGE,
            codigo: "demasiado_grande",
            mensaje: "El cuerpo del pedido es demasiado grande.".into(),
            campo: None,
            existente: None,
        }
    }

    /// 415: falta la cabecera `content-type: application/json`.
    pub fn sin_json() -> Self {
        Self {
            estado: StatusCode::UNSUPPORTED_MEDIA_TYPE,
            codigo: "sin_json",
            mensaje: "Envía el cuerpo como JSON, con la cabecera content-type: application/json.".into(),
            campo: None,
            existente: None,
        }
    }

    /// 503: el pedido pasó el tiempo máximo y se cortó; el cliente puede reintentar.
    pub fn tiempo_agotado() -> Self {
        Self {
            estado: StatusCode::SERVICE_UNAVAILABLE,
            codigo: "tiempo_agotado",
            mensaje: "El pedido tardó demasiado y se cortó. Intenta de nuevo en unos segundos.".into(),
            campo: None,
            existente: None,
        }
    }

    /// 401: el pedido no trae una sesión válida. Lleva `WWW-Authenticate: Bearer`, como pide OAuth 2 (RFC 6750).
    pub fn no_autenticado() -> Self {
        Self {
            estado: StatusCode::UNAUTHORIZED,
            codigo: "no_autenticado",
            mensaje: "Inicia sesión para continuar.".into(),
            campo: None,
            existente: None,
        }
    }

    /// 403: tiene sesión, pero su rol no le permite hacer esto.
    pub fn sin_permiso() -> Self {
        Self {
            estado: StatusCode::FORBIDDEN,
            codigo: "sin_permiso",
            mensaje: "Tu rol no te permite hacer esto.".into(),
            campo: None,
            existente: None,
        }
    }

    /// 403 con un código propio: tiene sesión y permiso en general, pero esto en particular no es suyo (`no_es_suyo`,
    /// `no_es_el_responsable`…). Para el 403 sin más, [`ErrorHttp::sin_permiso`].
    pub fn prohibido(codigo: &'static str, mensaje: impl Into<String>) -> Self {
        Self {
            estado: StatusCode::FORBIDDEN,
            codigo,
            mensaje: mensaje.into(),
            campo: None,
            existente: None,
        }
    }

    /// 429 con su propio código y mensaje: se pasó un tope de uso (por ejemplo, de correos que se pueden mandar). Nada se
    /// guardó ni se mandó; el mensaje dice cuándo se puede volver a intentar.
    pub fn demasiadas_solicitudes(codigo: &'static str, mensaje: impl Into<String>) -> Self {
        Self {
            estado: StatusCode::TOO_MANY_REQUESTS,
            codigo,
            mensaje: mensaje.into(),
            campo: None,
            existente: None,
        }
    }

    /// 404: lo pedido no existe (o es de otra empresa, que para quien pregunta es lo mismo).
    pub fn no_existe(mensaje: impl Into<String>) -> Self {
        Self {
            estado: StatusCode::NOT_FOUND,
            codigo: "no_existe",
            mensaje: mensaje.into(),
            campo: None,
            existente: None,
        }
    }

    /// 409: choca con lo que ya hay. `codigo` lo distingue: `ya_existe`, `conflicto_version`, `empresa_suspendida`…
    pub fn conflicto(codigo: &'static str, mensaje: impl Into<String>) -> Self {
        Self {
            estado: StatusCode::CONFLICT,
            codigo,
            mensaje: mensaje.into(),
            campo: None,
            existente: None,
        }
    }

    /// 409: choca con algo que ya existe y se dice cuál (`existente`): el cliente puede ir a ello en vez de crear otra cosa.
    pub fn conflicto_con_existente(
        codigo: &'static str,
        mensaje: impl Into<String>,
        existente: Uuid,
    ) -> Self {
        Self {
            existente: Some(existente),
            ..Self::conflicto(codigo, mensaje)
        }
    }

    /// 503 con su propio código y mensaje: algo de afuera (Keycloak, el correo) no respondió y lo pedido quedó a medias de
    /// forma que se puede repetir, o una función del servicio no está disponible porque falta configurarla (por ejemplo, dónde
    /// guardar las capturas de pago). El mensaje dice qué hacer. Distinto de [`ErrorHttp::no_disponible`], la base caída.
    pub fn no_disponible_con(codigo: &'static str, mensaje: impl Into<String>) -> Self {
        Self {
            estado: StatusCode::SERVICE_UNAVAILABLE,
            codigo,
            mensaje: mensaje.into(),
            campo: None,
            existente: None,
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
            existente: None,
        }
    }

    /// 500: algo falló adentro. El detalle ya se registró en las trazas.
    pub fn interno() -> Self {
        Self {
            estado: StatusCode::INTERNAL_SERVER_ERROR,
            codigo: "interno",
            mensaje: "Ocurrió un error inesperado. Ya quedó registrado.".into(),
            campo: None,
            existente: None,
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
                existente: self.existente,
            },
        };
        let mut r = (self.estado, Json(cuerpo)).into_response();
        if self.estado == StatusCode::UNAUTHORIZED {
            r.headers_mut()
                .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        r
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

/// Traduce el rechazo de Axum conservando su estado (413, 415 o 400) y con un mensaje fijo en español: el texto de
/// Axum está en inglés y trae detalles internos de serde. El detalle va a las trazas.
fn rechazo_json(e: JsonRejection) -> ErrorHttp {
    tracing::debug!(detalle = %e.body_text(), "cuerpo rechazado");
    match e.status() {
        StatusCode::PAYLOAD_TOO_LARGE => ErrorHttp::demasiado_grande(),
        StatusCode::UNSUPPORTED_MEDIA_TYPE => ErrorHttp::sin_json(),
        _ => ErrorHttp::pedido_mal_formado("El cuerpo no es un JSON válido o le falta un campo obligatorio."),
    }
}

fn rechazo_consulta(e: QueryRejection) -> ErrorHttp {
    tracing::debug!(detalle = %e.body_text(), "consulta rechazada");
    ErrorHttp::pedido_mal_formado("Los parámetros de la consulta no son válidos.")
}

fn rechazo_ruta(e: PathRejection) -> ErrorHttp {
    tracing::debug!(detalle = %e.body_text(), "ruta rechazada");
    ErrorHttp::pedido_mal_formado("La ruta no es válida: revisa que los ids tengan formato UUID.")
}

/// La capa que pone `X-Content-Type-Options: nosniff` en toda respuesta, para que un navegador no adivine el tipo del contenido
/// (issue #8). No pisa la cabecera si ya viene. La usan [`con_capas`] (por fuera de todo lo demás, así también la llevan el 404, el
/// 405 y los errores de las capas) y [`con_cors`] (el preflight `OPTIONS` se responde antes de llegar a las rutas).
fn sin_adivinar_tipo() -> SetResponseHeaderLayer<HeaderValue> {
    SetResponseHeaderLayer::if_not_present(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    )
}

/// Envuelve el router con las capas de resiliencia, de afuera hacia adentro: la cabecera `nosniff` ([`sin_adivinar_tipo`]), id de
/// pedido, trazas con ese id, pánicos convertidos en 500 sin detalles, tiempo máximo (503 en JSON), tope de cuerpo (413 en JSON) y, por dentro, el id del
/// pedido para la auditoría. [`Router::layer`] aplica la última por fuera.
pub fn con_capas(router: Router, tiempo_pedido: Duration) -> Router {
    router
        .layer(from_fn(con_id_para_auditar))
        .layer(DefaultBodyLimit::max(TOPE_CUERPO))
        .layer(from_fn(move |req: Request, next: Next| {
            cortar_si_tarda(req, next, tiempo_pedido)
        }))
        .layer(CatchPanicLayer::custom(respuesta_a_panico))
        .layer(PropagateRequestIdLayer::x_request_id())
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(span_del_pedido)
                .on_response(
                    DefaultOnResponse::new()
                        .level(Level::INFO)
                        .latency_unit(LatencyUnit::Millis),
                ),
        )
        .layer(SetRequestIdLayer::x_request_id(MakeRequestUuid))
        .layer(from_fn(distinguir_id_generado))
        .layer(sin_adivinar_tipo())
}

/// Pone a esas rutas un tope de pedidos a la vez, para que una ruta pública que recibe archivos no llene la memoria. El que no cabe
/// recibe 429 al instante, sin hacer cola ni leer su cuerpo. El tope es de todo el grupo de rutas.
pub fn con_tope_a_la_vez(rutas: Router, tope: usize) -> Router {
    let turnos = Arc::new(Semaphore::new(tope));
    rutas.layer(from_fn(move |req: Request, next: Next| {
        let turnos = Arc::clone(&turnos);
        async move {
            match turnos.try_acquire() {
                Ok(_turno) => next.run(req).await,
                Err(_) => ErrorHttp::demasiadas_solicitudes(
                    "demasiados_pedidos",
                    "Hay muchos pedidos en este momento. Vuelve a intentarlo en unos segundos.",
                )
                .into_response(),
            }
        }
    }))
}

/// Distingue la ausencia de cabecera antes de SetRequestIdLayer sin cambiar el id que usan las trazas.
async fn distinguir_id_generado(req: Request, next: Next) -> Response {
    if req.headers().contains_key("x-request-id") {
        next.run(req).await
    } else {
        crate::auditoria::ID_GENERADO.scope((), next.run(req)).await
    }
}

/// Deja el `x-request-id` del pedido a mano de la auditoría ([`crate::auditoria::id_de_pedido`]) mientras el pedido corre.
/// Si el id no sirve ([`crate::auditoria::id_aceptable`]), el pedido sigue sin él. Es la capa más interna: ya pasó por
/// [`SetRequestIdLayer`], así que siempre hay un id.
async fn con_id_para_auditar(req: Request, next: Next) -> Response {
    let id = req
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .and_then(crate::auditoria::id_aceptable)
        .map(str::to_owned);
    match id {
        Some(id) => crate::auditoria::con_id_de_pedido(id, next.run(req)).await,
        None => next.run(req).await,
    }
}

/// Solo los orígenes de `CRM_ORIGENES_CORS` pueden enviar el id del pedido para reintentar y leerlo junto a `Location`.
/// Envuelve las rutas de `apps/api` para responder `OPTIONS` antes de exigir sesión. Sin orígenes se deniega el acceso.
/// `apps/api/tests/contrato.rs` comprueba que los métodos coincidan con el contrato.
pub fn con_cors(router: Router, origenes: &[HeaderValue]) -> Router {
    if origenes.is_empty() {
        return router;
    }
    // `AllowOrigin::list` entra en pánico con «*»: la configuración ya lo rechaza, y aquí se filtra por si alguien
    // llama a esta función sin pasar por ella. Abrir a cualquier origen nunca es una opción con login.
    let lista: Vec<HeaderValue> = origenes
        .iter()
        .filter(|o| o.as_bytes() != b"*")
        .cloned()
        .collect();
    if lista.is_empty() {
        return router;
    }
    let id_pedido = HeaderName::from_static("x-request-id");
    router
        .layer(
            CorsLayer::new()
                .allow_origin(AllowOrigin::list(lista))
                .allow_methods([
                    Method::GET,
                    Method::POST,
                    Method::PUT,
                    Method::PATCH,
                    Method::DELETE,
                ])
                .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE, id_pedido.clone()])
                .expose_headers([header::LOCATION, id_pedido])
                .max_age(Duration::from_secs(600)),
        )
        // Por fuera de CORS: el preflight lo responde esa capa sin llegar a las rutas.
        .layer(sin_adivinar_tipo())
}

/// Corta el pedido si pasa `tope` y responde [`ErrorHttp::tiempo_agotado`]. Al cortarlo se suelta su transacción, que
/// PostgreSQL deshace.
async fn cortar_si_tarda(req: Request, next: Next, tope: Duration) -> Response {
    match tokio::time::timeout(tope, next.run(req)).await {
        Ok(respuesta) => respuesta,
        Err(_) => {
            tracing::warn!(tope_ms = tope.as_millis(), "pedido cortado por tiempo máximo");
            ErrorHttp::tiempo_agotado().into_response()
        }
    }
}

/// Cada respuesta deja una línea `info` con su estado y duración en milisegundos, dentro de este span.
/// La ruta tal como va a las trazas: un segmento de 64 hexadecimales es un código secreto (el de una página de pago) y se tapa, para
/// que nadie lo saque de los registros. Lo usa [`span_del_pedido`].
fn ruta_sin_secretos(ruta: &str) -> String {
    let es_secreto = |s: &str| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit());
    ruta.split('/')
        .map(|s| if es_secreto(s) { "…" } else { s })
        .collect::<Vec<_>>()
        .join("/")
}

/// El span de cada pedido lleva su `x-request-id` (lo pone [`SetRequestIdLayer`] antes), el método y la ruta: así
/// todas las trazas del pedido se pueden juntar por su id.
fn span_del_pedido(req: &Request) -> tracing::Span {
    let id = req
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("-");
    tracing::info_span!("pedido", id_pedido = %id, metodo = %req.method(), ruta = %ruta_sin_secretos(req.uri().path()))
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

/// El actor del pedido, que dejó el middleware de identidad. Si no está, el pedido no pasó por el login: 401.
pub struct ActorActual(pub kernel::Actor);

impl<S: Send + Sync> FromRequestParts<S> for ActorActual {
    type Rejection = ErrorHttp;

    /// Toma el [`kernel::Actor`] de las extensiones del pedido.
    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<kernel::Actor>()
            .cloned()
            .map(Self)
            .ok_or_else(ErrorHttp::no_autenticado)
    }
}

/// El correo VERIFICADO de la sesión de Keycloak, que dejó el middleware de identidad junto al actor. `None` si la cuenta no tiene
/// el correo verificado. Lo usa aceptar una invitación (spec 013, 013-R7), que exige el mismo correo al que se invitó. Se guarda
/// en las extensiones del pedido y se saca con este mismo tipo como extractor; si no está, el pedido no pasó por el login: 401.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorreoVerificadoActual(pub Option<String>);

impl<S: Send + Sync> FromRequestParts<S> for CorreoVerificadoActual {
    type Rejection = ErrorHttp;

    /// Toma el correo de las extensiones del pedido.
    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<Self>()
            .cloned()
            .ok_or_else(ErrorHttp::no_autenticado)
    }
}
