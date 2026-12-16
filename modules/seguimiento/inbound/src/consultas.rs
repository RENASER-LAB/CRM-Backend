//! Handlers de las consultas de seguimiento (`GET`): cada uno llama a un caso de uso de [`ConsultasSeguimiento`].

use crate::dto::{
    BandejaDto, ColumnaDto, FichaDto, FiltroBandejaDto, FiltroKanbanDto, KanbanDto, RendimientoDto,
    ResumenDto, TareaDeHoyDto,
};
use crate::error::a_http;
use axum::Json;
use axum::extract::State;
use kernel::{EmpresaId, OportunidadId};
use plataforma::http::{ActorActual, ConsultaValida, ErrorHttp, RutaValida};
use seguimiento_application::ConsultasSeguimiento;
use std::sync::Arc;
use uuid::Uuid;

/// `GET …/leads`: la bandeja con [`ConsultasSeguimiento::bandeja`].
pub(crate) async fn bandeja<Q: ConsultasSeguimiento>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(f): ConsultaValida<FiltroBandejaDto>,
) -> Result<Json<BandejaDto>, ErrorHttp> {
    let b = consultas
        .bandeja(&actor, EmpresaId::desde(empresa), f.into())
        .await
        .map_err(a_http)?;
    Ok(Json(b.into()))
}

/// `GET …/kanban`: las seis columnas con [`ConsultasSeguimiento::kanban`].
pub(crate) async fn kanban<Q: ConsultasSeguimiento>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(f): ConsultaValida<FiltroKanbanDto>,
) -> Result<Json<KanbanDto>, ErrorHttp> {
    let columnas = consultas
        .kanban(&actor, EmpresaId::desde(empresa), f.into())
        .await
        .map_err(a_http)?;
    Ok(Json(KanbanDto {
        etapas: columnas.into_iter().map(ColumnaDto::from).collect(),
    }))
}

/// `GET …/oportunidades/{o}`: la ficha con [`ConsultasSeguimiento::ficha`].
pub(crate) async fn ficha<Q: ConsultasSeguimiento>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, oportunidad)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<FichaDto>, ErrorHttp> {
    let f = consultas
        .ficha(
            &actor,
            EmpresaId::desde(empresa),
            OportunidadId::desde(oportunidad),
        )
        .await
        .map_err(a_http)?;
    Ok(Json(f.into()))
}

/// `GET …/tareas-hoy`: las tareas que vencen hoy o ya vencieron, con [`ConsultasSeguimiento::tareas_de_hoy`].
pub(crate) async fn tareas_de_hoy<Q: ConsultasSeguimiento>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
) -> Result<Json<Vec<TareaDeHoyDto>>, ErrorHttp> {
    let t = consultas
        .tareas_de_hoy(&actor, EmpresaId::desde(empresa))
        .await
        .map_err(a_http)?;
    Ok(Json(t.into_iter().map(Into::into).collect()))
}

/// `GET …/resumen`: los indicadores con [`ConsultasSeguimiento::resumen`].
pub(crate) async fn resumen<Q: ConsultasSeguimiento>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
) -> Result<Json<ResumenDto>, ErrorHttp> {
    let r = consultas
        .resumen(&actor, EmpresaId::desde(empresa))
        .await
        .map_err(a_http)?;
    Ok(Json(r.into()))
}

/// `GET …/rendimiento`: el rendimiento por asesor con [`ConsultasSeguimiento::rendimiento`].
pub(crate) async fn rendimiento<Q: ConsultasSeguimiento>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
) -> Result<Json<Vec<RendimientoDto>>, ErrorHttp> {
    let r = consultas
        .rendimiento(&actor, EmpresaId::desde(empresa))
        .await
        .map_err(a_http)?;
    Ok(Json(r.into_iter().map(Into::into).collect()))
}
