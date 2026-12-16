//! Handlers de los comandos de marcas (`POST` y `PATCH`): cada uno llama a un caso de uso de [`ComandosMarcas`].

use super::dto::{CrearMarcaDto, EditarMarcaDto, MarcaDto};
use crate::error::a_http;
use axum::Json;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use empresas_application::ComandosMarcas;
use kernel::{EmpresaId, MarcaId};
use plataforma::http::{ActorActual, ErrorHttp, JsonValido, RutaValida};
use std::sync::Arc;
use uuid::Uuid;

/// `POST …/marcas`: crea con [`ComandosMarcas::crear`] y responde 201 con `Location`.
pub(crate) async fn crear<C: ComandosMarcas>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    JsonValido(d): JsonValido<CrearMarcaDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let m = comandos
        .crear(&actor, EmpresaId::desde(empresa), d.into())
        .await
        .map_err(a_http)?;
    let ubicacion = format!("/v1/empresas/{empresa}/marcas/{}", m.id);
    Ok((
        StatusCode::CREATED,
        [(header::LOCATION, ubicacion)],
        Json(MarcaDto::from(m)),
    ))
}

/// `PATCH …/marcas/{marca_id}`: edita con [`ComandosMarcas::editar`]; exige `version`.
pub(crate) async fn editar<C: ComandosMarcas>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, marca)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<EditarMarcaDto>,
) -> Result<Json<MarcaDto>, ErrorHttp> {
    Ok(Json(
        comandos
            .editar(&actor, EmpresaId::desde(empresa), MarcaId::desde(marca), d.into())
            .await
            .map_err(a_http)?
            .into(),
    ))
}

/// `POST …/archivar`: con [`ComandosMarcas::archivar`]; repetirlo no cambia nada.
pub(crate) async fn archivar<C: ComandosMarcas>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, marca)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<MarcaDto>, ErrorHttp> {
    Ok(Json(
        comandos
            .archivar(&actor, EmpresaId::desde(empresa), MarcaId::desde(marca))
            .await
            .map_err(a_http)?
            .into(),
    ))
}

/// `POST …/activar`: con [`ComandosMarcas::activar`].
pub(crate) async fn activar<C: ComandosMarcas>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, marca)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<MarcaDto>, ErrorHttp> {
    Ok(Json(
        comandos
            .activar(&actor, EmpresaId::desde(empresa), MarcaId::desde(marca))
            .await
            .map_err(a_http)?
            .into(),
    ))
}
