//! Handlers de las consultas de aprobar y publicar (`GET`): cada uno llama a [`ConsultasSalida`] y arma la vista.

use super::dto::{CuentasDto, FilaDto, LimiteDto, ListaDto, MetricaDto, RangoDto, ReglasDto, SalidaDto};
use super::error::a_http;
use axum::Json;
use axum::extract::State;
use kernel::{EmpresaId, Limite};
use plataforma::http::{ActorActual, ConsultaValida, ErrorHttp, RutaValida};
use publicaciones_application::ports::inbound::salida::ConsultasSalida;
use publicaciones_application::ports::inbound::salida::{DestinoId, PublicacionId};
use std::sync::Arc;
use uuid::Uuid;

/// `GET …/publicaciones/cuentas`: dónde puede salir una publicación.
pub(crate) async fn cuentas<Q: ConsultasSalida>(
    State(q): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
) -> Result<Json<CuentasDto>, ErrorHttp> {
    let c = q
        .cuentas(&actor, EmpresaId::desde(empresa))
        .await
        .map_err(a_http)?;
    Ok(Json(CuentasDto {
        cuentas: c.into_iter().map(Into::into).collect(),
    }))
}

/// `GET …/publicaciones/{publicacion_id}/salida`: revisiones, destinos y el motivo por el que pasa por Coordinación.
pub(crate) async fn salida<Q: ConsultasSalida>(
    State(q): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, publicacion)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<SalidaDto>, ErrorHttp> {
    let s = q
        .salida(
            &actor,
            EmpresaId::desde(empresa),
            PublicacionId::desde(publicacion),
        )
        .await
        .map_err(a_http)?;
    Ok(Json(s.into()))
}

/// `GET …/publicaciones/calendario?desde=&hasta=`: los destinos de hasta una semana, con sus choques. Una hora mal escrita, 422.
pub(crate) async fn calendario<Q: ConsultasSalida>(
    State(q): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(rango): ConsultaValida<RangoDto>,
) -> Result<Json<ListaDto<FilaDto>>, ErrorHttp> {
    let (desde, hasta, limite) = rango
        .leer()
        .map_err(|campo| ErrorHttp::dato_invalido(campo, "usa una fecha y hora RFC 3339, con su zona"))?;
    let filas = q
        .calendario(&actor, EmpresaId::desde(empresa), desde, hasta, limite)
        .await
        .map_err(a_http)?;
    Ok(Json(ListaDto {
        datos: filas.into_iter().map(FilaDto::from).collect(),
    }))
}

/// `GET …/publicaciones/no-salieron`: los destinos fallidos o sin confirmar.
pub(crate) async fn no_salieron<Q: ConsultasSalida>(
    State(q): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(l): ConsultaValida<LimiteDto>,
) -> Result<Json<ListaDto<FilaDto>>, ErrorHttp> {
    let filas = q
        .no_salieron(&actor, EmpresaId::desde(empresa), Limite::desde(l.limite))
        .await
        .map_err(a_http)?;
    Ok(Json(ListaDto {
        datos: filas.into_iter().map(FilaDto::from).collect(),
    }))
}

/// `GET …/publicaciones/aprobacion/reglas`: las reglas con sus valores efectivos.
pub(crate) async fn reglas<Q: ConsultasSalida>(
    State(q): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
) -> Result<Json<ReglasDto>, ErrorHttp> {
    let r = q
        .reglas(&actor, EmpresaId::desde(empresa))
        .await
        .map_err(a_http)?;
    Ok(Json(r.into()))
}

/// `GET …/publicaciones/destinos/{destino_id}/metricas`: las cifras diarias.
pub(crate) async fn metricas<Q: ConsultasSalida>(
    State(q): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, destino)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<ListaDto<MetricaDto>>, ErrorHttp> {
    let m = q
        .metricas(&actor, EmpresaId::desde(empresa), DestinoId::desde(destino))
        .await
        .map_err(a_http)?;
    Ok(Json(ListaDto {
        datos: m.into_iter().map(MetricaDto::from).collect(),
    }))
}
