//! Handlers de las consultas de usuarios (`GET`): cada uno llama a un caso de uso de [`ConsultasUsuarios`]. Incluyen el
//! catálogo de permisos y los permisos de un rol.

use crate::dto::{FiltroDto, MarcasDto, MiembroDto, PaginaDto, PermisoDto, PermisosRolDto, RolDto};
use crate::error::a_http;
use crate::ids;
use axum::Json;
use axum::extract::State;
use kernel::{EmpresaId, RolId};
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

/// `GET /v1/permisos`: el catálogo de permisos con [`ConsultasUsuarios::catalogo_de_permisos`]. Cualquier persona con
/// sesión lo puede leer: el extractor del actor exige la sesión, aunque el catálogo no dependa de él.
pub(crate) async fn catalogo<Q: ConsultasUsuarios>(
    State(consultas): State<Arc<Q>>,
    ActorActual(_): ActorActual,
) -> Json<Vec<PermisoDto>> {
    Json(
        consultas
            .catalogo_de_permisos()
            .into_iter()
            .map(Into::into)
            .collect(),
    )
}

/// `GET …/roles/{rol_id}/permisos`: el rol con sus permisos y su versión, con [`ConsultasUsuarios::permisos_de_rol`].
pub(crate) async fn permisos_de_rol<Q: ConsultasUsuarios>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, rol)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<PermisosRolDto>, ErrorHttp> {
    let r = consultas
        .permisos_de_rol(&actor, EmpresaId::desde(empresa), RolId::desde(rol))
        .await
        .map_err(a_http)?;
    Ok(Json(r.into()))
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

/// `GET …/usuarios/{usuario_id}/marcas`: las marcas asignadas a la persona con [`ConsultasUsuarios::ver_marcas`].
pub(crate) async fn ver_marcas<Q: ConsultasUsuarios>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<MarcasDto>, ErrorHttp> {
    let (e, u) = ids(r);
    Ok(Json(
        consultas.ver_marcas(&actor, e, u).await.map_err(a_http)?.into(),
    ))
}
