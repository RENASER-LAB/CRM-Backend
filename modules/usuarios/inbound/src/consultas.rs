//! Handlers de las consultas de usuarios (`GET`): cada uno llama a un caso de uso de [`ConsultasUsuarios`].

use crate::dto::{FiltroDto, MiembroDto, PaginaDto, RolDto};
use crate::error::a_http;
use crate::ids;
use axum::Json;
use axum::extract::State;
use kernel::EmpresaId;
use plataforma::http::{ActorActual, ConsultaValida, ErrorHttp, RutaValida};
use std::sync::Arc;
use usuarios_application::ConsultasUsuarios;
use uuid::Uuid;

/// `GET …/roles`: los roles de la empresa con [`ConsultasUsuarios::roles`].
pub(crate) async fn roles<Q: ConsultasUsuarios>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
) -> Result<Json<Vec<RolDto>>, ErrorHttp> {
    let r = consultas
        .roles(&actor, EmpresaId::desde(empresa))
        .await
        .map_err(a_http)?;
    Ok(Json(r.into_iter().map(Into::into).collect()))
}

/// `GET …/usuarios`: una página con [`ConsultasUsuarios::listar`].
pub(crate) async fn listar<Q: ConsultasUsuarios>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(f): ConsultaValida<FiltroDto>,
) -> Result<Json<PaginaDto>, ErrorHttp> {
    Ok(Json(
        consultas
            .listar(&actor, EmpresaId::desde(empresa), f.into())
            .await
            .map_err(a_http)?
            .into(),
    ))
}

/// `GET …/usuarios/{usuario_id}`: una persona con [`ConsultasUsuarios::ver`].
pub(crate) async fn ver<Q: ConsultasUsuarios>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<MiembroDto>, ErrorHttp> {
    let (e, u) = ids(r);
    Ok(Json(consultas.ver(&actor, e, u).await.map_err(a_http)?.into()))
}
