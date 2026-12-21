//! Handlers de las consultas de anuncios: listan con [`ConsultasAnuncios`].

use crate::dto::{CuentaRespuesta, Lista, RecursoRespuesta};
use crate::error::a_http;
use anuncios_application::ConsultasAnuncios;
use axum::Json;
use axum::extract::State;
use kernel::{EmpresaId, MarcaId};
use plataforma::http::{ActorActual, ErrorHttp, RutaValida};
use std::sync::Arc;
use uuid::Uuid;

/// `GET …/anuncios/cuentas`.
pub(crate) async fn cuentas<Q: ConsultasAnuncios>(
    State(q): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
) -> Result<Json<Lista<CuentaRespuesta>>, ErrorHttp> {
    let v = q
        .cuentas(&actor, EmpresaId::desde(empresa))
        .await
        .map_err(a_http)?;
    Ok(Json(Lista {
        datos: v.into_iter().map(Into::into).collect(),
    }))
}

/// `GET …/marcas/{m}/recursos`.
pub(crate) async fn recursos<Q: ConsultasAnuncios>(
    State(q): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, marca)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<Lista<RecursoRespuesta>>, ErrorHttp> {
    let v = q
        .recursos(&actor, EmpresaId::desde(empresa), MarcaId::desde(marca))
        .await
        .map_err(a_http)?;
    Ok(Json(Lista {
        datos: v.into_iter().map(Into::into).collect(),
    }))
}
