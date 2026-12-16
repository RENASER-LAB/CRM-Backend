//! Handlers de las consultas de contactos (`GET`): cada uno llama a un caso de uso de [`ConsultasContactos`].

use crate::dto::{ContactoDto, FiltroDto, PaginaDto};
use crate::error::a_http;
use crate::ids;
use axum::Json;
use axum::extract::State;
use contactos_application::ConsultasContactos;
use kernel::EmpresaId;
use plataforma::http::{ActorActual, ConsultaValida, ErrorHttp, RutaValida};
use std::sync::Arc;
use uuid::Uuid;

/// `GET …/contactos`: una página con [`ConsultasContactos::listar`].
pub(crate) async fn listar<Q: ConsultasContactos>(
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

/// `GET …/contactos/{contacto_id}`: un contacto con [`ConsultasContactos::ver`].
pub(crate) async fn ver<Q: ConsultasContactos>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<ContactoDto>, ErrorHttp> {
    let (e, c) = ids(r);
    Ok(Json(consultas.ver(&actor, e, c).await.map_err(a_http)?.into()))
}
