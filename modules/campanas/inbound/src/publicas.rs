//! La landing pública (`/l/{codigo}/`), sin sesión: sirve la página aprobada con [`PaginasPublicas::pagina`]. Todo fallo (código
//! mal formado, campaña en borrador, terminada, de empresa suspendida o inexistente, ruta de más) responde el MISMO 404, sin ids
//! ni mensajes de la base. En B1 la página es un solo HTML.

use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use campanas_application::{CodigoPublico, PaginasPublicas};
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

/// Reserva la caché larga para los archivos verificados por el lector del paquete.
pub fn entregar(pagina: campanas_application::PaginaPublica, inmutable: bool, base: &str) -> Response {
    let tipo = match pagina.tipo.as_str() {
        "text/html" | "text/css" | "text/javascript" => format!("{}; charset=utf-8", pagina.tipo),
        _ => pagina.tipo,
    };
    let cache = if pagina.prueba {
        "private, no-store"
    } else if inmutable && !pagina.subida {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let Ok(tipo) = HeaderValue::from_str(&tipo) else {
        return no_existe();
    };
    let mut r = (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, tipo),
            (header::CACHE_CONTROL, HeaderValue::from_static(cache)),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
        ],
        pagina.bytes,
    )
        .into_response();
    if let Some((valor, vida)) = pagina.temporal {
        // Los ZIP importados pueden guardar imágenes y estilos fuera de v/. La firma sigue ligada al archivo.
        let subruta = if pagina.subida { "" } else { "v/" };
        let cookie =
            format!("rn_activos={valor}; Path={base}{subruta}; Max-Age={vida}; HttpOnly; SameSite=Strict");
        let Ok(cabecera) = cookie.parse() else {
            return no_existe();
        };
        r.headers_mut().insert(header::SET_COOKIE, cabecera);
    }
    if pagina.prueba {
        r.headers_mut()
            .insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    }
    if pagina.subida {
        // El original permanece intacto. El navegador solo ejecuta guiones servidos por el CRM.
        r.headers_mut().insert(header::CONTENT_SECURITY_POLICY,HeaderValue::from_static("default-src 'none'; form-action 'none'; script-src 'self'; connect-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self' data:; media-src 'self'; base-uri 'none'; frame-ancestors 'none'"));
    }
    r
}

/// Extrae exclusivamente el permiso de activos del ensayo, sin copiar credenciales privadas.
pub fn permiso_activos(cabeceras: &HeaderMap) -> Option<String> {
    cabeceras
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|h| h.to_str().ok())
        .flat_map(|s| s.split(';'))
        .find_map(|s| s.trim().strip_prefix("rn_activos=").map(str::to_owned))
}

/// Sirve la página o el 404. El host delimita el permiso temporal de recursos por código.
async fn servir<P: PaginasPublicas>(
    p: &P,
    ruta: &str,
    codigo: &str,
    prueba: Option<&str>,
    metodo: Method,
    cabeceras: &HeaderMap,
) -> Response {
    let host = cabeceras
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .map(str::to_ascii_lowercase);
    let permiso = permiso_activos(cabeceras);
    match p
        .pagina(ruta, codigo, prueba, host.as_deref(), permiso.as_deref())
        .await
    {
        Ok(Some(mut pagina)) => {
            if metodo != Method::GET {
                pagina.temporal = None;
            }
            entregar(
                pagina,
                campanas_application::activo(ruta).is_some(),
                &format!("/l/{codigo}/"),
            )
        }
        Ok(None) => no_existe(),
        Err(e) => ErrorHttp::from(e).into_response(),
    }
}

/// Redirige al directorio de la campaña sin consultarla. Conserva intactas la atribución y la firma.
pub(crate) async fn con_barra(uri: Uri) -> Response {
    let Some(codigo) = uri.path().strip_prefix("/l/") else {
        return no_existe();
    };
    if CodigoPublico::leer(codigo).is_err() {
        return no_existe();
    }
    let consulta = uri.query().map(|q| format!("?{q}")).unwrap_or_default();
    let destino = format!("/l/{codigo}/{consulta}");
    (
        StatusCode::TEMPORARY_REDIRECT,
        [
            (header::LOCATION, destino.as_str()),
            (header::CACHE_CONTROL, "no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
        ],
    )
        .into_response()
}

/// `GET /l/{codigo}/` usa la misma portada que `/l/{codigo}/index.html`.
pub(crate) async fn pagina<P: PaginasPublicas>(
    State(p): State<Arc<P>>,
    RutaValida(codigo): RutaValida<String>,
    Query(q): Query<ConPrueba>,
    metodo: Method,
    cabeceras: HeaderMap,
) -> Response {
    servir(
        p.as_ref(),
        "index.html",
        &codigo,
        q.prueba.as_deref(),
        metodo,
        &cabeceras,
    )
    .await
}

/// La lista cerrada del kit rechaza el resto de rutas, incluidas las fuentes.
pub(crate) async fn con_resto<P: PaginasPublicas>(
    State(p): State<Arc<P>>,
    RutaValida((codigo, resto)): RutaValida<(String, String)>,
    Query(q): Query<ConPrueba>,
    metodo: Method,
    cabeceras: HeaderMap,
) -> Response {
    // Guion constante sin información de campañas, incluso en borrador con enlace de prueba.
    if resto == "montaje.js" {
        return (
            [
                (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            include_str!("montaje.js"),
        )
            .into_response();
    }
    servir(
        p.as_ref(),
        &resto,
        &codigo,
        q.prueba.as_deref(),
        metodo,
        &cabeceras,
    )
    .await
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
