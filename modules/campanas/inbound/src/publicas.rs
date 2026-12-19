//! La landing pública (`/l/{codigo}/`), sin sesión: sirve la página aprobada con [`PaginasPublicas::pagina`]. Todo fallo (código
//! mal formado, campaña en borrador, terminada, de empresa suspendida o inexistente, ruta de más) responde el MISMO 404, sin ids
//! ni mensajes de la base. En B1 la página es un solo HTML.

use axum::extract::{Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use campanas_application::PaginasPublicas;
use plataforma::http::{ErrorHttp, RutaValida};
use serde::Deserialize;
use std::sync::Arc;

/// `?prueba=…`: la marca del enlace «Abrir la página para probar».
#[derive(Deserialize)]
pub(crate) struct ConPrueba {
    prueba: Option<String>,
}

/// El 404 de toda la landing pública: siempre el mismo cuerpo.
pub(crate) fn no_existe() -> Response {
    ErrorHttp::no_existe("No existe.").into_response()
}

/// Sirve la página o el 404; si la base no responde, 503.
async fn servir<P: PaginasPublicas>(p: &P, ruta: &str, codigo: &str, prueba: Option<&str>) -> Response {
    match p.pagina(ruta, codigo, prueba).await {
        Ok(Some(pagina)) => {
            let tipo = if pagina.tipo.starts_with("text/") {
                format!("{}; charset=utf-8", pagina.tipo)
            } else {
                pagina.tipo
            };
            let tipo =
                HeaderValue::from_str(&tipo).unwrap_or(HeaderValue::from_static("text/html; charset=utf-8"));
            (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, tipo),
                    // La página aprobada puede cambiar al aprobar otra: no se guarda en caché sin volver a preguntar.
                    (header::CACHE_CONTROL, HeaderValue::from_static("no-cache")),
                    (
                        header::X_CONTENT_TYPE_OPTIONS,
                        HeaderValue::from_static("nosniff"),
                    ),
                ],
                pagina.bytes,
            )
                .into_response()
        }
        Ok(None) => no_existe(),
        Err(e) => ErrorHttp::from(e).into_response(),
    }
}

/// `GET /l/{codigo}`, `/l/{codigo}/` y `/l/{codigo}/index.html`.
pub(crate) async fn pagina<P: PaginasPublicas>(
    State(p): State<Arc<P>>,
    RutaValida(codigo): RutaValida<String>,
    Query(q): Query<ConPrueba>,
) -> Response {
    servir(p.as_ref(), "index.html", &codigo, q.prueba.as_deref()).await
}

/// La lista cerrada del kit rechaza el resto de rutas, incluidas las fuentes.
pub(crate) async fn con_resto<P: PaginasPublicas>(
    State(p): State<Arc<P>>,
    RutaValida((codigo, resto)): RutaValida<(String, String)>,
    Query(q): Query<ConPrueba>,
) -> Response {
    servir(p.as_ref(), &resto, &codigo, q.prueba.as_deref()).await
}

/// Inserta solo la configuración pública en el guion, sin la firma, datos del contacto ni credenciales.
fn guion(codigo: &str, datos: campanas_application::MedicionPublica) -> String {
    let etapas: Vec<_> = datos
        .etapas
        .iter()
        .enumerate()
        .map(|(i, e)| serde_json::json!({"e":e.evento, "n":e.nombre, "o":i+1, "d":e.disparador}))
        .collect();
    let config = serde_json::json!({
        "codigo":codigo, "pixel":datos.pixel, "prefijo":datos.prefijo, "etapas":etapas, "prueba":datos.prueba
    });
    let seguro = config.to_string().replace('<', "\\u003c");
    include_str!("medicion.js").replacen("/*CONFIG*/null", &seguro, 1)
}

/// Sirve el mismo guion inerte si no hay medición disponible, incluso para un código inexistente.
pub(crate) async fn medicion<P: PaginasPublicas>(
    State(p): State<Arc<P>>,
    RutaValida(codigo): RutaValida<String>,
    Query(q): Query<ConPrueba>,
) -> Response {
    let js = match p.medicion(&codigo, q.prueba.as_deref()).await {
        Ok(Some(datos)) => guion(&codigo, datos),
        Ok(None) => "/* Sin medición configurada. */".to_owned(),
        Err(e) => return ErrorHttp::from(e).into_response(),
    };
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        js,
    )
        .into_response()
}
