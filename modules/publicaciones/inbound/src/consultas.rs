//! Handlers de las consultas de publicaciones (`GET`): cada uno llama a [`ConsultasPublicaciones`].

use crate::dto::{FiltroPublicacionesDto, PaginaDto, PublicacionDto};
use crate::error::consulta_a_http;
use axum::Json;
use axum::extract::State;
use kernel::EmpresaId;
use plataforma::http::{ActorActual, ConsultaValida, ErrorHttp, RutaValida};
use publicaciones_application::ports::inbound::{ConsultasPublicaciones, FiltroPublicaciones};
use publicaciones_application::ports::outbound::PublicacionId;
use std::sync::Arc;
use uuid::Uuid;

/// `GET …/publicaciones`: una página con [`ConsultasPublicaciones::listar`], de la más nueva a la más vieja. El cursor
/// `despues` mal escrito es un dato inválido (422).
pub(crate) async fn listar<Q: ConsultasPublicaciones>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(f): ConsultaValida<FiltroPublicacionesDto>,
) -> Result<Json<PaginaDto>, ErrorHttp> {
    let despues = f
        .despues()
        .map_err(|motivo| ErrorHttp::dato_invalido("despues", motivo))?;
    let filtro = FiltroPublicaciones {
        estado: f.estado(),
        despues,
        limite: f.limite(),
    };
    Ok(Json(
        consultas
            .listar(&actor, EmpresaId::desde(empresa), filtro)
            .await
            .map_err(consulta_a_http)?
            .into(),
    ))
}

/// `GET …/publicaciones/{publicacion_id}`: una publicación con [`ConsultasPublicaciones::ver`].
pub(crate) async fn ver<Q: ConsultasPublicaciones>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, publicacion)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<PublicacionDto>, ErrorHttp> {
    Ok(Json(
        consultas
            .ver(
                &actor,
                EmpresaId::desde(empresa),
                PublicacionId::desde(publicacion),
            )
            .await
            .map_err(consulta_a_http)?
            .into(),
    ))
}
