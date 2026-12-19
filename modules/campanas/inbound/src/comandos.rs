//! Handlers de los comandos de campañas: cada uno llama a [`ComandosCampanas`] y, si cambia la campaña, responde su ficha como
//! quedó (leída con [`ConsultasCampanas::ficha`]).

use crate::dto::{CrearCampanaDto, EditarCampanaDto, FichaRespuesta, LandingDto, PruebaRespuesta};
use crate::error::a_http;
use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use campanas_application::{ComandosCampanas, ConsultasCampanas, ControlDeLanding};
use kernel::{Actor, CampanaId, EmpresaId};
use plataforma::http::{ActorActual, ErrorHttp, JsonValido, RutaValida};
use std::sync::Arc;
use uuid::Uuid;

/// El estado de las rutas: los comandos y las consultas.
pub(crate) type Estado<C, Q> = (Arc<C>, Arc<Q>);

/// La ficha como quedó después de un cambio.
async fn ficha<Q: ConsultasCampanas>(
    q: &Q,
    actor: &Actor,
    empresa: EmpresaId,
    c: CampanaId,
) -> Result<Json<FichaRespuesta>, ErrorHttp> {
    let f = q.ficha(actor, empresa, c).await.map_err(a_http)?;
    Ok(Json((&f).into()))
}

/// `POST …/campanas`: crea la campaña en borrador (201 con su ficha y `Location`).
pub(crate) async fn crear<C: ComandosCampanas, Q: ConsultasCampanas>(
    State((c, q)): State<Estado<C, Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    JsonValido(d): JsonValido<CrearCampanaDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let empresa_id = EmpresaId::desde(empresa);
    let id = c.crear(&actor, empresa_id, d.a_datos()?).await.map_err(a_http)?;
    let ubicacion = format!("/v1/empresas/{empresa}/campanas/{}", id.valor());
    let f = ficha(q.as_ref(), &actor, empresa_id, id).await?;
    Ok((StatusCode::CREATED, [(header::LOCATION, ubicacion)], f))
}

/// `PATCH …/campanas/{c}`: edita los datos (solo en borrador, con `version`).
pub(crate) async fn editar<C: ComandosCampanas, Q: ConsultasCampanas>(
    State((c, q)): State<Estado<C, Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, campana)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<EditarCampanaDto>,
) -> Result<Json<FichaRespuesta>, ErrorHttp> {
    let (e, id) = (EmpresaId::desde(empresa), CampanaId::desde(campana));
    c.editar(&actor, e, id, d.a_cambio()?).await.map_err(a_http)?;
    ficha(q.as_ref(), &actor, e, id).await
}

/// `PUT …/campanas/{c}/landing`: la landing y su cuestionario con la regla de editar preguntas.
pub(crate) async fn guardar_landing<C: ComandosCampanas, Q: ConsultasCampanas>(
    State((c, q)): State<Estado<C, Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, campana)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<LandingDto>,
) -> Result<Json<FichaRespuesta>, ErrorHttp> {
    let (e, id) = (EmpresaId::desde(empresa), CampanaId::desde(campana));
    c.guardar_landing(&actor, e, id, d.a_pedido()?)
        .await
        .map_err(a_http)?;
    ficha(q.as_ref(), &actor, e, id).await
}

/// `POST …/landing/pagina`: sube una página HTML (cuerpo crudo `text/html`, hasta 5 MB; el multipart pediría un crate nuevo).
pub(crate) async fn subir_pagina<C: ComandosCampanas, Q: ConsultasCampanas>(
    State((c, q)): State<Estado<C, Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, campana)): RutaValida<(Uuid, Uuid)>,
    cabeceras: HeaderMap,
    cuerpo: Bytes,
) -> Result<Json<FichaRespuesta>, ErrorHttp> {
    let tipo = cabeceras
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if !tipo.trim().to_ascii_lowercase().starts_with("text/html") {
        return Err(ErrorHttp::dato_invalido("pagina", "la página va como text/html"));
    }
    let (e, id) = (EmpresaId::desde(empresa), CampanaId::desde(campana));
    c.subir_pagina(&actor, e, id, cuerpo.to_vec())
        .await
        .map_err(a_http)?;
    ficha(q.as_ref(), &actor, e, id).await
}

/// `POST …/landing/revision`: revisa la página vigente.
pub(crate) async fn revisar<C: ControlDeLanding, Q: ConsultasCampanas>(
    State((c, q)): State<Estado<C, Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, campana)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<FichaRespuesta>, ErrorHttp> {
    let (e, id) = (EmpresaId::desde(empresa), CampanaId::desde(campana));
    c.revisar(&actor, e, id).await.map_err(a_http)?;
    ficha(q.as_ref(), &actor, e, id).await
}

/// `POST …/pasos/{paso}`: completa el paso 4 (`enlace`) o el 5 (`aprobar`) si es el que toca.
pub(crate) async fn completar_paso<C: ControlDeLanding, Q: ConsultasCampanas>(
    State((c, q)): State<Estado<C, Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, campana, paso)): RutaValida<(Uuid, Uuid, String)>,
) -> Result<Json<FichaRespuesta>, ErrorHttp> {
    let (e, id) = (EmpresaId::desde(empresa), CampanaId::desde(campana));
    c.completar_paso(&actor, e, id, &paso).await.map_err(a_http)?;
    ficha(q.as_ref(), &actor, e, id).await
}

/// `POST …/comprobaciones/{clave}`: `abrio` (el CRM comprueba su link) o `meta` («Ya lo vi en Meta»).
pub(crate) async fn comprobar<C: ComandosCampanas, Q: ConsultasCampanas>(
    State((c, q)): State<Estado<C, Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, campana, clave)): RutaValida<(Uuid, Uuid, String)>,
) -> Result<Json<FichaRespuesta>, ErrorHttp> {
    let (e, id) = (EmpresaId::desde(empresa), CampanaId::desde(campana));
    c.comprobar(&actor, e, id, &clave).await.map_err(a_http)?;
    ficha(q.as_ref(), &actor, e, id).await
}

/// `POST …/prueba`: el enlace «Abrir la página para probar» con su marca de 24 horas.
pub(crate) async fn prueba<C: ComandosCampanas, Q: ConsultasCampanas>(
    State((c, _)): State<Estado<C, Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, campana)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<PruebaRespuesta>, ErrorHttp> {
    let enlace = c
        .enlace_de_prueba(&actor, EmpresaId::desde(empresa), CampanaId::desde(campana))
        .await
        .map_err(a_http)?;
    Ok(Json(enlace.into()))
}

/// `POST …/publicar`.
pub(crate) async fn publicar<C: ComandosCampanas, Q: ConsultasCampanas>(
    State((c, q)): State<Estado<C, Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, campana)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<FichaRespuesta>, ErrorHttp> {
    let (e, id) = (EmpresaId::desde(empresa), CampanaId::desde(campana));
    c.publicar(&actor, e, id).await.map_err(a_http)?;
    ficha(q.as_ref(), &actor, e, id).await
}

/// `POST …/terminar`.
pub(crate) async fn terminar<C: ComandosCampanas, Q: ConsultasCampanas>(
    State((c, q)): State<Estado<C, Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, campana)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<FichaRespuesta>, ErrorHttp> {
    let (e, id) = (EmpresaId::desde(empresa), CampanaId::desde(campana));
    c.terminar(&actor, e, id).await.map_err(a_http)?;
    ficha(q.as_ref(), &actor, e, id).await
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Copia {
    version: i32,
    origen_id: Uuid,
}

/// Devuelve la ficha de destino con los nuevos identificadores de las preguntas.
pub(crate) async fn copiar_cuestionario<C: ComandosCampanas, Q: ConsultasCampanas>(
    State((c, q)): State<Estado<C, Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, campana)): RutaValida<(Uuid, Uuid)>,
    JsonValido(p): JsonValido<Copia>,
) -> Result<Json<FichaRespuesta>, ErrorHttp> {
    let (e, id) = (EmpresaId::desde(empresa), CampanaId::desde(campana));
    c.copiar_cuestionario(&actor, e, id, CampanaId::desde(p.origen_id), p.version)
        .await
        .map_err(a_http)?;
    ficha(q.as_ref(), &actor, e, id).await
}
