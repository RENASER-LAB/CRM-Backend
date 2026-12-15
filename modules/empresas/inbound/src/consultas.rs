//! Handlers de las consultas de empresas (`GET`): cada uno llama a un caso de uso de [`ConsultasEmpresas`].

use crate::dto::{EmpresaDto, FiltroDto, PaginaDto};
use crate::error::a_http;
use axum::Json;
use axum::extract::State;
use empresas_application::ConsultasEmpresas;
use kernel::EmpresaId;
use plataforma::http::{ActorActual, ConsultaValida, ErrorHttp, RutaValida};
use std::sync::Arc;
use uuid::Uuid;

/// `GET /v1/empresas`: una página con [`ConsultasEmpresas::listar`].
pub(crate) async fn listar<Q: ConsultasEmpresas>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    ConsultaValida(f): ConsultaValida<FiltroDto>,
) -> Result<Json<PaginaDto>, ErrorHttp> {
    Ok(Json(
        consultas.listar(&actor, f.into()).await.map_err(a_http)?.into(),
    ))
}

/// `GET /v1/empresas/{id}`: una empresa con [`ConsultasEmpresas::ver`].
pub(crate) async fn ver<Q: ConsultasEmpresas>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(id): RutaValida<Uuid>,
) -> Result<Json<EmpresaDto>, ErrorHttp> {
    Ok(Json(
        consultas
            .ver(&actor, EmpresaId::desde(id))
            .await
            .map_err(a_http)?
            .into(),
    ))
}
