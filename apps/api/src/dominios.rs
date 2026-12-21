//! Separa las autoridades del ensayo antes de entrar al router de la API y sus sesiones.
use crate::campanas::Publico;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::{Query, Request, State};
use axum::http::{Method, StatusCode, header, uri::Authority};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use campanas_application::{EntregaSitio, Sitios, SolicitudSitio, UsoSitio};
use kernel::{EmpresaId, MarcaId};
use plataforma::{
    config::DominiosLocales,
    http::{self, ErrorHttp},
};
use serde::Deserialize;
use std::{sync::Arc, time::Duration};
use tower::ServiceExt;

struct Puerta {
    config: DominiosLocales,
    sitios: Router,
}

struct Servicios {
    paginas: Arc<Publico>,
    publicas: Router,
}

#[derive(Clone)]
struct Destino {
    dominio: String,
    empresa: EmpresaId,
    marca: MarcaId,
}

#[derive(Deserialize)]
struct Enlace {
    prueba: Option<String>,
}

#[derive(Deserialize)]
struct Registro {
    marca_prueba: Option<String>,
}

/// El sitio tiene los mismos topes de tiempo y cabeceras de seguridad, sin CORS privado.
pub(super) fn separar(
    api: Router,
    config: DominiosLocales,
    paginas: Arc<Publico>,
    publicas: Router,
    tiempo: Duration,
) -> Router {
    let sitios = Router::new()
        .fallback(atender)
        .with_state(Arc::new(Servicios { paginas, publicas }));
    let puerta = Puerta {
        config,
        sitios: http::con_capas(sitios, tiempo),
    };
    Router::new()
        .fallback_service(api)
        .layer(from_fn_with_state(Arc::new(puerta), dirigir))
}

/// La misma respuesta para un host desconocido, una base privada y una página inexistente.
fn ausente() -> Response {
    ErrorHttp::no_existe("No existe.").into_response()
}

/// No se interpretan cabeceras de proxies. La URI absoluta, el host único y el puerto deben concordar.
fn host(req: &Request, puerto: u16) -> Option<String> {
    let mut valores = req.headers().get_all(header::HOST).iter();
    let valor = valores.next()?.to_str().ok()?.to_ascii_lowercase();
    if valores.next().is_some()
        || req
            .uri()
            .authority()
            .is_some_and(|a| !a.as_str().eq_ignore_ascii_case(&valor))
    {
        return None;
    }
    let autoridad = valor.parse::<Authority>().ok()?;
    let nombre = autoridad.host();
    (valor == format!("{nombre}:{puerto}") || (puerto == 80 && valor == nombre)).then(|| nombre.to_owned())
}

/// Solo una petición local de la API puede llegar a la sesión. Se descartan las credenciales ajenas al sitio.
async fn dirigir(State(p): State<Arc<Puerta>>, mut req: Request, next: Next) -> Response {
    let Some(dominio) = host(&req, p.config.puerto) else {
        return ausente();
    };
    if matches!(dominio.as_str(), "127.0.0.1" | "[::1]" | "localhost") {
        return next.run(req).await;
    }
    let Some((empresa, marca)) = p.config.asignacion(&dominio) else {
        return ausente();
    };
    req.extensions_mut().insert(Destino {
        dominio,
        empresa,
        marca,
    });
    req.headers_mut().remove(header::AUTHORIZATION);
    p.sitios.clone().oneshot(req).await.unwrap_or_else(|e| match e {})
}

/// El enlace de prueba viaja en la URL de lectura o en el mismo JSON que después valida captación.
async fn prueba(req: &mut Request, uso: UsoSitio) -> Result<Option<String>, Response> {
    if uso != UsoSitio::Registro {
        return Query::<Enlace>::try_from_uri(req.uri())
            .map(|q| q.0.prueba)
            .map_err(|_| ausente());
    }
    let cuerpo = std::mem::take(req.body_mut());
    let bytes = to_bytes(cuerpo, captacion_inbound::MAX_CUERPO)
        .await
        .map_err(|_| ErrorHttp::demasiado_grande().into_response())?;
    let marca = serde_json::from_slice::<Registro>(&bytes)
        .ok()
        .and_then(|r| r.marca_prueba);
    *req.body_mut() = Body::from(bytes);
    Ok(marca)
}

/// Solo se delegan registro y medición, con el código leído de la base y sin reenviar cookies.
async fn atender(State(servicios): State<Arc<Servicios>>, mut req: Request) -> Response {
    let Some(destino) = req.extensions_mut().remove::<Destino>() else {
        return ausente();
    };
    let uso = match *req.method() {
        Method::GET => UsoSitio::Visita,
        Method::HEAD => UsoSitio::SoloCabeceras,
        Method::POST if req.uri().path().ends_with("/registro") => UsoSitio::Registro,
        _ => return ausente(),
    };
    let marca = match prueba(&mut req, uso).await {
        Ok(marca) => marca,
        Err(r) => return r,
    };
    let permiso = campanas_inbound::permiso_activos(req.headers());
    req.headers_mut().remove(header::COOKIE);
    let s = SolicitudSitio {
        empresa: destino.empresa,
        marca: destino.marca,
        dominio: &destino.dominio,
        ruta: req.uri().path(),
        prueba: marca.as_deref(),
        permiso: permiso.as_deref(),
        uso,
    };
    let entrega = match servicios.paginas.sitio(s).await {
        Ok(Some(entrega)) => entrega,
        Ok(None) => return ausente(),
        Err(e) => return ErrorHttp::from(e).into_response(),
    };
    let query = req.uri().query().map(|q| format!("?{q}")).unwrap_or_default();
    let ruta = match entrega {
        EntregaSitio::ConBarra => {
            let url = format!("{}/{query}", req.uri().path());
            return (
                StatusCode::TEMPORARY_REDIRECT,
                [
                    (header::LOCATION, url.as_str()),
                    (header::CACHE_CONTROL, "no-store"),
                ],
            )
                .into_response();
        }
        EntregaSitio::Archivo { pagina, base, activo } => {
            let mut r = campanas_inbound::entregar(pagina, activo, &base);
            if uso == UsoSitio::SoloCabeceras {
                *r.body_mut() = Body::empty();
            }
            return r;
        }
        EntregaSitio::Montaje(codigo) => format!("/l/{codigo}/montaje.js"),
        EntregaSitio::Registro(codigo) => format!("/l/{codigo}/registro"),
        EntregaSitio::Medicion(codigo) => format!("/l/{codigo}/medicion.js{query}"),
    };
    let Ok(uri) = ruta.parse() else { return ausente() };
    *req.uri_mut() = uri;
    servicios
        .publicas
        .clone()
        .oneshot(req)
        .await
        .unwrap_or_else(|e| match e {})
}
