//! Handlers de las consultas de marcas (`GET`): cada uno llama a un caso de uso de [`ConsultasMarcas`].

use super::dto::{FiltroMarcasDto, MarcaDto, PaginaMarcasDto};
use crate::error::a_http;
use axum::Json;
use axum::extract::State;
use empresas_application::ConsultasMarcas;
use kernel::{EmpresaId, MarcaId};
use plataforma::http::{ActorActual, ConsultaValida, ErrorHttp, RutaValida};
use std::sync::Arc;
use uuid::Uuid;

/// `GET …/marcas`: una página con [`ConsultasMarcas::listar`].
pub(crate) async fn listar<Q: ConsultasMarcas>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(f): ConsultaValida<FiltroMarcasDto>,
) -> Result<Json<PaginaMarcasDto>, ErrorHttp> {
    Ok(Json(
        consultas
            .listar(&actor, EmpresaId::desde(empresa), f.into())
            .await
            .map_err(a_http)?
            .into(),
    ))
}

/// `GET …/marcas/{marca_id}`: una marca con [`ConsultasMarcas::ver`].
pub(crate) async fn ver<Q: ConsultasMarcas>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, marca)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<MarcaDto>, ErrorHttp> {
    Ok(Json(
        consultas
            .ver(&actor, EmpresaId::desde(empresa), MarcaId::desde(marca))
            .await
            .map_err(a_http)?
            .into(),
    ))
}
