//! Handlers de las consultas del equipo (`GET`): cada uno llama a un caso de uso de [`ConsultasChats`].

use crate::dto::{
    AsesorDto, CanalDto, ChatDeAsesoresDto, ChatDetalleDto, FiltroCanalesDto, FiltroDto, LineaDto,
    LineaSalidaDto, PaginaBandejaDto, PaginaMensajesDto, PlantillaDto, RespuestaRapidaDto,
};
use crate::error::a_http;
use axum::Json;
use axum::extract::State;
use conversaciones_application::ConsultasChats;
use kernel::{CanalId, ConversacionId, EmpresaId};
use plataforma::http::{ActorActual, ConsultaValida, ErrorHttp, RutaValida};
use std::sync::Arc;
use uuid::Uuid;

/// `GET …/lineas`: los números con [`ConsultasChats::lineas`].
pub(crate) async fn lineas<Q: ConsultasChats>(
    State(q): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
) -> Result<Json<Vec<LineaSalidaDto>>, ErrorHttp> {
    let v = q
        .lineas(&actor, EmpresaId::desde(empresa))
        .await
        .map_err(a_http)?;
    Ok(Json(v.into_iter().map(Into::into).collect()))
}

/// `GET …/canales`: los canales de cualquier plataforma con [`ConsultasChats::canales`]; pide `chats:administrar`.
pub(crate) async fn canales<Q: ConsultasChats>(
    State(q): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(f): ConsultaValida<FiltroCanalesDto>,
) -> Result<Json<Vec<CanalDto>>, ErrorHttp> {
    let v = q
        .canales(&actor, EmpresaId::desde(empresa), f.into())
        .await
        .map_err(a_http)?;
    Ok(Json(v.into_iter().map(Into::into).collect()))
}

/// `GET …/conversaciones`: una página de la bandeja con [`ConsultasChats::listar`].
pub(crate) async fn listar<Q: ConsultasChats>(
    State(q): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(f): ConsultaValida<FiltroDto>,
) -> Result<Json<PaginaBandejaDto>, ErrorHttp> {
    let p = q
        .listar(&actor, EmpresaId::desde(empresa), f.into())
        .await
        .map_err(a_http)?;
    Ok(Json(p.into()))
}

/// `GET …/conversaciones/{c}`: un chat con sus mensajes por página, con [`ConsultasChats::ver`].
pub(crate) async fn ver<Q: ConsultasChats>(
    State(q): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, chat)): RutaValida<(Uuid, Uuid)>,
    ConsultaValida(p): ConsultaValida<PaginaMensajesDto>,
) -> Result<Json<ChatDetalleDto>, ErrorHttp> {
    let v = q
        .ver(
            &actor,
            EmpresaId::desde(empresa),
            ConversacionId::desde(chat),
            p.into(),
        )
        .await
        .map_err(a_http)?;
    Ok(Json(v.into()))
}

/// `GET …/respuestas-rapidas`: con [`ConsultasChats::respuestas_rapidas`].
pub(crate) async fn respuestas_rapidas<Q: ConsultasChats>(
    State(q): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
) -> Result<Json<Vec<RespuestaRapidaDto>>, ErrorHttp> {
    let v = q
        .respuestas_rapidas(&actor, EmpresaId::desde(empresa))
        .await
        .map_err(a_http)?;
    Ok(Json(v.into_iter().map(Into::into).collect()))
}

/// `GET …/plantillas`: con [`ConsultasChats::plantillas`], de un número (`?linea=`) o de todos.
pub(crate) async fn plantillas<Q: ConsultasChats>(
    State(q): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(l): ConsultaValida<LineaDto>,
) -> Result<Json<Vec<PlantillaDto>>, ErrorHttp> {
    let v = q
        .plantillas(&actor, EmpresaId::desde(empresa), l.linea.map(CanalId::desde))
        .await
        .map_err(a_http)?;
    Ok(Json(v.into_iter().map(Into::into).collect()))
}

/// `GET …/asesores`: con [`ConsultasChats::asesores`]; las personas a las que se les puede pasar un chat (`?chat=` limita a
/// quienes ven su marca).
pub(crate) async fn asesores<Q: ConsultasChats>(
    State(q): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(p): ConsultaValida<ChatDeAsesoresDto>,
) -> Result<Json<Vec<AsesorDto>>, ErrorHttp> {
    let v = q
        .asesores(
            &actor,
            EmpresaId::desde(empresa),
            p.chat.map(ConversacionId::desde),
        )
        .await
        .map_err(a_http)?;
    Ok(Json(v.into_iter().map(Into::into).collect()))
}
