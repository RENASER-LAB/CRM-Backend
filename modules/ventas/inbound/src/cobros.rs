//! Los ajustes de cobro (029-R6): `GET` y `PUT` de toda la empresa (`…/cobros`) o de una marca (`…/marcas/{m}/cobros`).

use crate::error::a_http;
use crate::pagina::{CuentaDto, YapeDto, imagen, tipo_declarado};
use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::extract::rejection::BytesRejection;
use axum::http::HeaderMap;
use axum::response::Response;
use kernel::{EmpresaId, MarcaId};
use plataforma::http::{ActorActual, ConsultaValida, ErrorHttp, JsonValido, RutaValida};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use uuid::Uuid;
use ventas_application::{
    AjustesDeCobro, AjustesDeCobroVista, DatosCuenta, DatosYape, ImagenQr, NuevosAjustesDeCobro,
};

/// Los ajustes guardados.
#[derive(Serialize)]
pub(crate) struct AjustesDto {
    yape: Option<YapeDto>,
    cuentas: Vec<CuentaConMonedaDto>,
    medios: Vec<&'static str>,
    version: Option<String>,
}

/// Una cuenta con su moneda.
#[derive(Serialize)]
struct CuentaConMonedaDto {
    moneda: &'static str,
    #[serde(flatten)]
    cuenta: CuentaDto,
}

impl From<AjustesDeCobroVista> for AjustesDto {
    /// Pasa la vista al DTO.
    fn from(a: AjustesDeCobroVista) -> Self {
        Self {
            yape: a.yape.map(YapeDto::from),
            cuentas: a
                .cuentas
                .into_iter()
                .map(|c| CuentaConMonedaDto {
                    moneda: c.moneda,
                    cuenta: c.cuenta.into(),
                })
                .collect(),
            medios: a.medios,
            version: a.version,
        }
    }
}

/// El cuerpo del `PUT`: reemplaza todo lo guardado.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GuardarAjustesDto {
    yape: Option<GuardarYapeDto>,
    cuentas: Vec<GuardarCuentaDto>,
    medios: Vec<String>,
    version: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GuardarYapeDto {
    celular: String,
    titular: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GuardarCuentaDto {
    banco: String,
    moneda: String,
    numero: String,
    interbancario: Option<String>,
    titular: String,
}

impl From<GuardarAjustesDto> for NuevosAjustesDeCobro {
    /// Pasa el cuerpo a la orden del caso de uso, que la valida con el dominio.
    fn from(d: GuardarAjustesDto) -> Self {
        Self {
            yape: d.yape.map(|y| DatosYape {
                celular: y.celular,
                titular: y.titular,
            }),
            cuentas: d
                .cuentas
                .into_iter()
                .map(|c| DatosCuenta {
                    banco: c.banco,
                    moneda: c.moneda,
                    numero: c.numero,
                    interbancario: c.interbancario,
                    titular: c.titular,
                })
                .collect(),
            medios: d.medios,
            version: d.version,
        }
    }
}

/// `GET …/cobros`: los de toda la empresa, con [`AjustesDeCobro::ver_ajustes`].
pub(crate) async fn ver_de_empresa<A: AjustesDeCobro>(
    State(ajustes): State<Arc<A>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
) -> Result<Json<AjustesDto>, ErrorHttp> {
    let v = ajustes.ver_ajustes(&actor, EmpresaId::desde(empresa), None).await;
    Ok(Json(v.map_err(a_http)?.into()))
}

/// `GET …/marcas/{m}/cobros`: los propios de la marca, con [`AjustesDeCobro::ver_ajustes`].
pub(crate) async fn ver_de_marca<A: AjustesDeCobro>(
    State(ajustes): State<Arc<A>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, marca)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<AjustesDto>, ErrorHttp> {
    let marca = Some(MarcaId::desde(marca));
    let v = ajustes
        .ver_ajustes(&actor, EmpresaId::desde(empresa), marca)
        .await;
    Ok(Json(v.map_err(a_http)?.into()))
}

/// `PUT …/cobros`: los de toda la empresa, con [`AjustesDeCobro::guardar_ajustes`].
pub(crate) async fn guardar_de_empresa<A: AjustesDeCobro>(
    State(ajustes): State<Arc<A>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    JsonValido(d): JsonValido<GuardarAjustesDto>,
) -> Result<Json<AjustesDto>, ErrorHttp> {
    let v = ajustes
        .guardar_ajustes(&actor, EmpresaId::desde(empresa), None, d.into())
        .await;
    Ok(Json(v.map_err(a_http)?.into()))
}

/// `PUT …/marcas/{m}/cobros`: los de una marca, con [`AjustesDeCobro::guardar_ajustes`].
pub(crate) async fn guardar_de_marca<A: AjustesDeCobro>(
    State(ajustes): State<Arc<A>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, marca)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<GuardarAjustesDto>,
) -> Result<Json<AjustesDto>, ErrorHttp> {
    let marca = Some(MarcaId::desde(marca));
    let v = ajustes
        .guardar_ajustes(&actor, EmpresaId::desde(empresa), marca, d.into())
        .await;
    Ok(Json(v.map_err(a_http)?.into()))
}

/// La query del `PUT …/cobros/qr`: la versión de los ajustes que se estaba viendo.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct VersionQuery {
    version: Option<String>,
}

/// El cuerpo crudo de la imagen y su tipo, como la captura de un pago.
fn qr_de(
    cabeceras: &HeaderMap,
    cuerpo: Result<Bytes, BytesRejection>,
    version: Option<String>,
) -> Result<ImagenQr, ErrorHttp> {
    let bytes = cuerpo.map_err(|_| ErrorHttp::demasiado_grande())?;
    Ok(ImagenQr {
        content_type: tipo_declarado(cabeceras),
        bytes: bytes.to_vec(),
        version,
    })
}

/// `PUT …/cobros/qr`: el QR del Yape de toda la empresa, con [`AjustesDeCobro::subir_qr`].
pub(crate) async fn subir_qr_de_empresa<A: AjustesDeCobro>(
    State(ajustes): State<Arc<A>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(q): ConsultaValida<VersionQuery>,
    cabeceras: HeaderMap,
    cuerpo: Result<Bytes, BytesRejection>,
) -> Result<Json<AjustesDto>, ErrorHttp> {
    let qr = qr_de(&cabeceras, cuerpo, q.version)?;
    let v = ajustes
        .subir_qr(&actor, EmpresaId::desde(empresa), None, qr)
        .await;
    Ok(Json(v.map_err(a_http)?.into()))
}

/// `PUT …/marcas/{m}/cobros/qr`: el QR del Yape de una marca, con [`AjustesDeCobro::subir_qr`].
pub(crate) async fn subir_qr_de_marca<A: AjustesDeCobro>(
    State(ajustes): State<Arc<A>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, marca)): RutaValida<(Uuid, Uuid)>,
    ConsultaValida(q): ConsultaValida<VersionQuery>,
    cabeceras: HeaderMap,
    cuerpo: Result<Bytes, BytesRejection>,
) -> Result<Json<AjustesDto>, ErrorHttp> {
    let qr = qr_de(&cabeceras, cuerpo, q.version)?;
    let marca = Some(MarcaId::desde(marca));
    let v = ajustes
        .subir_qr(&actor, EmpresaId::desde(empresa), marca, qr)
        .await;
    Ok(Json(v.map_err(a_http)?.into()))
}

/// `GET …/cobros/qr`: la imagen del QR de toda la empresa, con [`AjustesDeCobro::ver_qr`].
pub(crate) async fn ver_qr_de_empresa<A: AjustesDeCobro>(
    State(ajustes): State<Arc<A>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
) -> Result<Response, ErrorHttp> {
    let v = ajustes.ver_qr(&actor, EmpresaId::desde(empresa), None).await;
    Ok(imagen(v.map_err(a_http)?))
}

/// `GET …/marcas/{m}/cobros/qr`: la imagen del QR de una marca, con [`AjustesDeCobro::ver_qr`].
pub(crate) async fn ver_qr_de_marca<A: AjustesDeCobro>(
    State(ajustes): State<Arc<A>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, marca)): RutaValida<(Uuid, Uuid)>,
) -> Result<Response, ErrorHttp> {
    let marca = Some(MarcaId::desde(marca));
    let v = ajustes.ver_qr(&actor, EmpresaId::desde(empresa), marca).await;
    Ok(imagen(v.map_err(a_http)?))
}
