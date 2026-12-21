//! La página de pago (spec 029): dos rutas públicas, sin sesión, que se abren con el código del enlace. Las respuestas no se guardan en
//! ningún caché: cambian con cada pago y llevan a dónde pagar.

use crate::error::a_http;
use axum::Json;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::http::{HeaderName, HeaderValue};
use axum::response::{IntoResponse, Response};
use plataforma::http::{ConsultaValida, ErrorHttp};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use time::OffsetDateTime;
use ventas_application::{
    CapturaDePagina, CapturaPublica, CapturaVista, CuentaVista, ErrorServicioVentas, PaginaPublica,
    PaginaVista, YapeVista,
};

/// Lo que se responde a quien abre la página.
#[derive(Serialize)]
struct PaginaDto {
    estado: &'static str,
    marca: Option<String>,
    concepto: String,
    moneda: &'static str,
    por_pagar_centimos: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    vence_en: Option<OffsetDateTime>,
    medios: Vec<&'static str>,
    yape: Option<YapeDto>,
    cuentas: Vec<CuentaDto>,
}

/// El Yape al que se paga. Lo comparten la página y los ajustes.
#[derive(Serialize)]
pub(crate) struct YapeDto {
    celular: String,
    titular: String,
    tiene_qr: bool,
}

impl From<YapeVista> for YapeDto {
    /// Pasa la vista al DTO.
    fn from(y: YapeVista) -> Self {
        Self {
            celular: y.celular,
            titular: y.titular,
            tiene_qr: y.tiene_qr,
        }
    }
}

/// Una cuenta a la que se transfiere. La comparten la página y los ajustes.
#[derive(Serialize)]
pub(crate) struct CuentaDto {
    banco: String,
    numero: String,
    interbancario: Option<String>,
    titular: String,
}

impl From<CuentaVista> for CuentaDto {
    /// Pasa la vista al DTO.
    fn from(c: CuentaVista) -> Self {
        Self {
            banco: c.banco,
            numero: c.numero,
            interbancario: c.interbancario,
            titular: c.titular,
        }
    }
}

impl From<PaginaVista> for PaginaDto {
    /// Pasa la vista al DTO.
    fn from(p: PaginaVista) -> Self {
        Self {
            estado: p.estado,
            marca: p.marca,
            concepto: p.concepto,
            moneda: p.moneda,
            por_pagar_centimos: p.por_pagar_centimos,
            vence_en: p.vence_en,
            medios: p.medios,
            yape: p.yape.map(YapeDto::from),
            cuentas: p.cuentas.into_iter().map(CuentaDto::from).collect(),
        }
    }
}

/// Traduce el error para quien no tiene sesión: el código que no abre nada dice solo eso.
fn publico(e: ErrorServicioVentas) -> ErrorHttp {
    match e {
        ErrorServicioVentas::NoExiste(_) => ErrorHttp::no_existe("Este enlace de pago no existe."),
        otro => a_http(otro),
    }
}

/// `GET /v1/pagar/{codigo}`: qué se cobra y cómo pagarlo, con [`PaginaPublica::ver`].
pub(crate) async fn ver<P: PaginaPublica>(
    State(pagina): State<Arc<P>>,
    Path(codigo): Path<String>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let vista = pagina.ver(&codigo).await.map_err(publico)?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(PaginaDto::from(vista)),
    ))
}

/// La query de `POST /v1/pagar/{codigo}/captura` (el cuerpo es la imagen).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CapturaQuery {
    medio: String,
    monto_centimos: Option<i64>,
}

/// `POST /v1/pagar/{codigo}/captura?medio=…&monto_centimos=…`: el cuerpo es la imagen (PNG, JPEG o WEBP, con su `Content-Type`). La
/// registra por revisar con [`CapturaPublica::subir_captura`] y responde 204.
pub(crate) async fn subir_captura<K: CapturaPublica>(
    State(capturas): State<Arc<K>>,
    Path(codigo): Path<String>,
    ConsultaValida(q): ConsultaValida<CapturaQuery>,
    cabeceras: HeaderMap,
    cuerpo: Result<Bytes, BytesRejection>,
) -> Result<StatusCode, ErrorHttp> {
    let bytes = cuerpo.map_err(|_| ErrorHttp::demasiado_grande())?;
    let captura = CapturaDePagina {
        medio: q.medio,
        monto_centimos: q.monto_centimos,
        content_type: tipo_declarado(&cabeceras),
        bytes: bytes.to_vec(),
    };
    capturas.subir_captura(&codigo, captura).await.map_err(publico)?;
    Ok(StatusCode::NO_CONTENT)
}

/// El `Content-Type` del pedido, o vacío si falta. Lo comparten las dos rutas que reciben una captura.
pub(crate) fn tipo_declarado(cabeceras: &HeaderMap) -> String {
    cabeceras
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned()
}

/// Responde una imagen guardada con su tipo, sin que el navegador adivine otro ni la guarde en caché. La comparten el QR de la página y
/// el de los ajustes.
pub(crate) fn imagen(c: CapturaVista) -> Response {
    let cabeceras = [
        (header::CONTENT_TYPE, HeaderValue::from_static(c.mime)),
        (
            HeaderName::from_static("x-content-type-options"),
            HeaderValue::from_static("nosniff"),
        ),
        (
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        ),
    ];
    (StatusCode::OK, cabeceras, c.bytes).into_response()
}

/// `GET /v1/pagar/{codigo}/qr`: la imagen del QR de Yape, con [`PaginaPublica::qr`], solo mientras se puede pagar con Yape.
pub(crate) async fn qr<P: PaginaPublica>(
    State(pagina): State<Arc<P>>,
    Path(codigo): Path<String>,
) -> Result<Response, ErrorHttp> {
    Ok(imagen(pagina.qr(&codigo).await.map_err(publico)?))
}
