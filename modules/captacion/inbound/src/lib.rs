//! Adaptador HTTP del receptor único de registro (plan §9): `POST /l/{codigo}/registro`, sin sesión y fuera de `exigir_sesion`.
//! Lee el contrato único (tope de cuerpo de 16 KB: 413), saca la IP de la conexión o del proxy configurado (nunca del cuerpo)
//! y el dominio de `Origin`, llama a [`RecibirRegistros::recibir`] y responde siempre lo mismo: 202 con un cuerpo fijo exista o no
//! la persona; 404 uniforme; 422 con el campo; 429 con `Retry-After`; y 409 `registro_nuevo`, la única excepción.

use axum::extract::{ConnectInfo, DefaultBodyLimit, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use captacion_application::{ErrorRecepcion, EventIds, OrigenPedido, PedidoRegistro, RecibirRegistros};
use plataforma::http::{ErrorHttp, JsonValido, RutaValida};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;
use uuid::Uuid;

/// Tope del cuerpo del registro (pregunta 11).
pub const MAX_CUERPO: usize = 16 * 1024;

/// Lo que necesitan las rutas: el caso de uso y, si hay proxy, la cabecera de donde sale la IP.
pub struct Receptor<R> {
    pub registros: Arc<R>,
    pub cabecera_ip: Option<HeaderName>,
}

/// La ruta pública del receptor.
pub fn rutas<R: RecibirRegistros + 'static>(receptor: Receptor<R>) -> Router {
    Router::new()
        .route(
            "/l/{codigo}/registro",
            post(recibir::<R>).layer(DefaultBodyLimit::max(MAX_CUERPO)),
        )
        .with_state(Arc::new(receptor))
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct UtmDto {
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    medium: Option<String>,
    #[serde(default)]
    campaign: Option<String>,
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    term: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct EventIdsDto {
    #[serde(default)]
    lead: Option<String>,
    #[serde(default)]
    complete_registration: Option<String>,
}

/// El contrato único (R24).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RegistroDto {
    registro_id: Uuid,
    #[serde(default)]
    pagina: Option<String>,
    paso: i16,
    completo: bool,
    respuestas: BTreeMap<String, Value>,
    #[serde(default)]
    utm: Option<UtmDto>,
    #[serde(default)]
    ctwa_clid: Option<String>,
    #[serde(default)]
    fbclid: Option<String>,
    #[serde(default)]
    fbp: Option<String>,
    #[serde(default)]
    fbc: Option<String>,
    #[serde(default)]
    event_ids: Option<EventIdsDto>,
    consentimiento_version: String,
    acepta_privacidad: bool,
    #[serde(default)]
    marca_prueba: Option<String>,
    #[serde(default)]
    enviado_en: Option<String>,
    /// El campo trampa: una persona no lo ve ni lo llena.
    #[serde(default)]
    sitio_web: Option<String>,
    #[serde(default)]
    calificado: Option<bool>,
    #[serde(default)]
    puntaje: Option<i32>,
}

/// Una respuesta: texto, lista de textos (opción múltiple) o booleano (`true` = marcada).
fn valores(v: &Value) -> Option<Vec<String>> {
    match v {
        Value::String(s) => Some(vec![s.clone()]),
        Value::Bool(true) => Some(vec!["true".to_owned()]),
        Value::Bool(false) | Value::Null => Some(Vec::new()),
        Value::Array(a) if a.len() <= 50 => a.iter().map(|x| x.as_str().map(str::to_owned)).collect(),
        _ => None,
    }
}

/// Lee una cabecera como texto, solo si es ASCII visible.
fn cabecera(h: &HeaderMap, nombre: &HeaderName) -> Option<String> {
    h.get(nombre).and_then(|v| v.to_str().ok()).map(str::to_owned)
}

/// El 422 de un campo.
fn invalido(campo: &'static str, motivo: &str) -> Response {
    ErrorHttp::dato_invalido(campo, motivo).into_response()
}

/// `POST /l/{codigo}/registro`.
async fn recibir<R: RecibirRegistros>(
    State(r): State<Arc<Receptor<R>>>,
    RutaValida(codigo): RutaValida<String>,
    conexion: Option<axum::Extension<ConnectInfo<std::net::SocketAddr>>>,
    h: HeaderMap,
    JsonValido(d): JsonValido<RegistroDto>,
) -> Response {
    if d.respuestas.len() > 200
        || d.pagina.as_ref().is_some_and(|p| p.len() > 2_000)
        || d.enviado_en.as_ref().is_some_and(|e| e.len() > 64)
    {
        return invalido("respuestas", "el envío es demasiado grande");
    }
    let mut respuestas = Vec::with_capacity(d.respuestas.len());
    for (id, v) in &d.respuestas {
        let (Ok(id), Some(v)) = (Uuid::parse_str(id), valores(v)) else {
            return invalido(
                "respuestas",
                "cada respuesta va por el id de su pregunta: texto, lista o booleano",
            );
        };
        respuestas.push((id, v));
    }
    let ip = r
        .cabecera_ip
        .as_ref()
        .and_then(|n| cabecera(&h, n))
        .and_then(|v| v.split(',').next().map(|x| x.trim().to_owned()))
        .filter(|x| x.parse::<std::net::IpAddr>().is_ok())
        .or_else(|| conexion.map(|axum::Extension(ConnectInfo(dir))| dir.ip().to_string()));
    let dominio = cabecera(&h, &header::ORIGIN)
        .map(|o| {
            o.trim_start_matches("https://")
                .trim_start_matches("http://")
                .to_owned()
        })
        .filter(|o| o.len() <= 253);
    let utm = d.utm.unwrap_or_default();
    let ids = d.event_ids.unwrap_or_default();
    let pedido = PedidoRegistro {
        codigo,
        registro_id: d.registro_id,
        paso: d.paso,
        completo: d.completo,
        respuestas,
        origen: OrigenPedido {
            utm_source: utm.source,
            utm_medium: utm.medium,
            utm_campaign: utm.campaign,
            utm_content: utm.content,
            utm_term: utm.term,
            ctwa_clid: d.ctwa_clid,
            fbclid: d.fbclid,
            fbp: d.fbp,
            fbc: d.fbc,
        },
        event_ids: EventIds {
            lead: ids.lead,
            complete_registration: ids.complete_registration,
        },
        consentimiento_version: d.consentimiento_version,
        acepta_privacidad: d.acepta_privacidad,
        marca_prueba: d.marca_prueba,
        trampa: d.sitio_web,
        calificado_navegador: d.calificado,
        puntaje_navegador: d.puntaje,
        ip,
        agente: cabecera(&h, &header::USER_AGENT),
        dominio,
    };
    match r.registros.recibir(pedido).await {
        Ok(()) => (
            StatusCode::ACCEPTED,
            Json(serde_json::json!({"estado": "recibido"})),
        )
            .into_response(),
        Err(ErrorRecepcion::NoExiste) => ErrorHttp::no_existe("No existe.").into_response(),
        Err(ErrorRecepcion::SinCasilla) => invalido(
            "acepta_privacidad",
            "Para registrarte, acepta la política de privacidad.",
        ),
        Err(ErrorRecepcion::DatoInvalido { campo, motivo }) => invalido(campo, &motivo),
        Err(ErrorRecepcion::Demasiados { reintentar_en }) => {
            let mut resp = ErrorHttp::demasiadas_solicitudes(
                "demasiados_registros",
                "Hay muchos registros a la vez: intenta en un momento.",
            )
            .into_response();
            if let Ok(v) = HeaderValue::from_str(&reintentar_en.to_string()) {
                resp.headers_mut().insert(header::RETRY_AFTER, v);
            }
            resp
        }
        Err(ErrorRecepcion::RegistroNuevo) => ErrorHttp::conflicto(
            "registro_nuevo",
            "Cambió el teléfono: la página vuelve a enviar con un registro nuevo.",
        )
        .into_response(),
        Err(ErrorRecepcion::Almacen(a)) => ErrorHttp::from(a).into_response(),
    }
}
