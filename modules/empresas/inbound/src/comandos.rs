//! Handlers de los comandos de empresas (`POST` y `PATCH`): cada uno llama a un caso de uso de [`ComandosEmpresas`].

use crate::dto::{CrearDto, EditarDto, EmpresaDto};
use crate::error::a_http;
use axum::Json;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use empresas_application::ComandosEmpresas;
use kernel::EmpresaId;
use plataforma::http::{ActorActual, ErrorHttp, JsonValido, RutaValida};
use std::sync::Arc;
use uuid::Uuid;

/// `POST /v1/empresas`: crea con [`ComandosEmpresas::crear`] y responde 201 con `Location`.
pub(crate) async fn crear<C: ComandosEmpresas>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    JsonValido(d): JsonValido<CrearDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let e = comandos.crear(&actor, d.into()).await.map_err(a_http)?;
    let ubicacion = format!("/v1/empresas/{}", e.id);
    Ok((
        StatusCode::CREATED,
        [(header::LOCATION, ubicacion)],
        Json(EmpresaDto::from(e)),
    ))
}

/// `PATCH /v1/empresas/{id}`: edita con [`ComandosEmpresas::editar`]; exige `version`.
pub(crate) async fn editar<C: ComandosEmpresas>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(id): RutaValida<Uuid>,
    JsonValido(d): JsonValido<EditarDto>,
) -> Result<Json<EmpresaDto>, ErrorHttp> {
    Ok(Json(
        comandos
            .editar(&actor, EmpresaId::desde(id), d.into())
            .await
            .map_err(a_http)?
            .into(),
    ))
}

/// `POST /v1/empresas/{id}/suspender`: con [`ComandosEmpresas::suspender`]; repetirlo no cambia nada.
pub(crate) async fn suspender<C: ComandosEmpresas>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(id): RutaValida<Uuid>,
) -> Result<Json<EmpresaDto>, ErrorHttp> {
    Ok(Json(
        comandos
            .suspender(&actor, EmpresaId::desde(id))
            .await
            .map_err(a_http)?
            .into(),
    ))
}

/// `POST /v1/empresas/{id}/activar`: con [`ComandosEmpresas::activar`].
pub(crate) async fn activar<C: ComandosEmpresas>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(id): RutaValida<Uuid>,
) -> Result<Json<EmpresaDto>, ErrorHttp> {
    Ok(Json(
        comandos
            .activar(&actor, EmpresaId::desde(id))
            .await
            .map_err(a_http)?
            .into(),
    ))
}
