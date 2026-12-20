//! Handlers de los comandos de documentos (`POST` y `PUT`): cada uno llama a un caso de uso de [`ComandosDocumentos`].

use crate::dto::{DocumentoDto, RolesDto, SubirDto};
use crate::error::a_http;
use crate::ids;
use axum::Json;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use ia_application::ComandosDocumentos;
use kernel::EmpresaId;
use plataforma::http::{ActorActual, ErrorHttp, JsonValido, RutaValida};
use std::sync::Arc;
use uuid::Uuid;

/// `POST …/documentos`: sube el documento con [`ComandosDocumentos::subir`]. Responde 202 con `Location` (queda
/// `procesando` hasta que el trabajador calcule sus vectores) o 200 si ya existía uno con el mismo `origen`.
pub(crate) async fn subir<C: ComandosDocumentos>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    JsonValido(d): JsonValido<SubirDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let (vista, nuevo) = comandos
        .subir(&actor, EmpresaId::desde(empresa), d.into())
        .await
        .map_err(a_http)?;
    let ubicacion = format!("/v1/empresas/{empresa}/documentos/{}", vista.id.valor());
    let estado = if nuevo {
        StatusCode::ACCEPTED
    } else {
        StatusCode::OK
    };
    Ok((
        estado,
        [(header::LOCATION, ubicacion)],
        Json(DocumentoDto::from(vista)),
    ))
}

/// `PUT …/documentos/{documento_id}/roles`: reemplaza los roles con [`ComandosDocumentos::cambiar_roles`].
pub(crate) async fn cambiar_roles<C: ComandosDocumentos>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<RolesDto>,
) -> Result<Json<DocumentoDto>, ErrorHttp> {
    let (e, doc) = ids(r);
    Ok(Json(
        comandos
            .cambiar_roles(&actor, e, doc, d.en_roles())
            .await
            .map_err(a_http)?
            .into(),
    ))
}

/// `POST …/documentos/{documento_id}/archivar`: con [`ComandosDocumentos::archivar`].
pub(crate) async fn archivar<C: ComandosDocumentos>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<DocumentoDto>, ErrorHttp> {
    let (e, doc) = ids(r);
    Ok(Json(
        comandos.archivar(&actor, e, doc).await.map_err(a_http)?.into(),
    ))
}

/// `POST …/documentos/{documento_id}/reactivar`: con [`ComandosDocumentos::reactivar`].
pub(crate) async fn reactivar<C: ComandosDocumentos>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<DocumentoDto>, ErrorHttp> {
    let (e, doc) = ids(r);
    Ok(Json(
        comandos.reactivar(&actor, e, doc).await.map_err(a_http)?.into(),
    ))
}

/// `POST …/documentos/{documento_id}/reintentar`: con [`ComandosDocumentos::reintentar`].
pub(crate) async fn reintentar<C: ComandosDocumentos>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<DocumentoDto>, ErrorHttp> {
    let (e, doc) = ids(r);
    Ok(Json(
        comandos.reintentar(&actor, e, doc).await.map_err(a_http)?.into(),
    ))
}
