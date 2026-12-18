//! Handlers de las consultas de documentos (`GET`): cada uno llama a un caso de uso de [`ConsultasDocumentos`].

use crate::dto::{DocumentoDto, FiltroDto, PaginaDto};
use crate::error::a_http;
use crate::ids;
use axum::Json;
use axum::extract::State;
use ia_application::ConsultasDocumentos;
use kernel::EmpresaId;
use plataforma::http::{ActorActual, ConsultaValida, ErrorHttp, RutaValida};
use std::sync::Arc;
use uuid::Uuid;

/// `GET …/documentos`: una página con [`ConsultasDocumentos::listar`].
pub(crate) async fn listar<Q: ConsultasDocumentos>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(f): ConsultaValida<FiltroDto>,
) -> Result<Json<PaginaDto>, ErrorHttp> {
    let (despues, limite) = f.partes();
    Ok(Json(
        consultas
            .listar(&actor, EmpresaId::desde(empresa), despues, limite)
            .await
            .map_err(a_http)?
            .into(),
    ))
}

/// `GET …/documentos/{documento_id}`: un documento con sus roles, con [`ConsultasDocumentos::ver`].
pub(crate) async fn ver<Q: ConsultasDocumentos>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<DocumentoDto>, ErrorHttp> {
    let (e, d) = ids(r);
    Ok(Json(consultas.ver(&actor, e, d).await.map_err(a_http)?.into()))
}
