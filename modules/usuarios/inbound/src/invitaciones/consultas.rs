//! Handler de las consultas de invitaciones (`GET`): llama a [`ConsultasInvitaciones`].

use super::dto::InvitacionDto;
use super::error::a_http;
use axum::Json;
use axum::extract::State;
use kernel::EmpresaId;
use plataforma::http::{ActorActual, ErrorHttp, RutaValida};
use std::sync::Arc;
use usuarios_application::ConsultasInvitaciones;
use uuid::Uuid;

/// `GET …/invitaciones`: las pendientes y vencidas de la empresa con [`ConsultasInvitaciones::pendientes`].
pub(crate) async fn pendientes<Q: ConsultasInvitaciones>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
) -> Result<Json<Vec<InvitacionDto>>, ErrorHttp> {
    let lista = consultas
        .pendientes(&actor, EmpresaId::desde(empresa))
        .await
        .map_err(a_http)?;
    Ok(Json(lista.into_iter().map(Into::into).collect()))
}
