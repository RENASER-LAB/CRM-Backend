//! Handlers de los comandos del equipo (`POST`): cada uno llama a un caso de uso de [`ComandosChats`] con el actor del pedido.
//! No deciden el permiso (ARCH-02): eso lo hace el caso de uso.

use crate::dto::{ChatEstadoDto, MensajeDto, NotaDto, NotaEntradaDto, PasarDto, ResolverDto, ResponderDto};
use crate::error::a_http;
use axum::Json;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use conversaciones_application::ComandosChats;
use kernel::{ConversacionId, EmpresaId, MensajeId};
use plataforma::http::{ActorActual, ErrorHttp, JsonValido, RutaValida};
use std::sync::Arc;
use uuid::Uuid;

/// Los ids de una ruta con empresa y chat.
fn ids((empresa, chat): (Uuid, Uuid)) -> (EmpresaId, ConversacionId) {
    (EmpresaId::desde(empresa), ConversacionId::desde(chat))
}

/// `POST …/conversaciones/{c}/tomar`: con [`ComandosChats::tomar`].
pub(crate) async fn tomar<C: ComandosChats>(
    State(c): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<ChatEstadoDto>, ErrorHttp> {
    let (e, chat) = ids(r);
    Ok(Json(c.tomar(&actor, e, chat).await.map_err(a_http)?.into()))
}

/// `POST …/conversaciones/{c}/mensajes`: responde con [`ComandosChats::responder`]; 201 con `Location` del chat.
pub(crate) async fn responder<C: ComandosChats>(
    State(c): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<ResponderDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let (e, chat) = ids(r);
    let m = c.responder(&actor, e, chat, d.into()).await.map_err(a_http)?;
    let ubicacion = format!("/v1/empresas/{}/conversaciones/{}", r.0, r.1);
    Ok((
        StatusCode::CREATED,
        [(header::LOCATION, ubicacion)],
        Json(MensajeDto::from(m)),
    ))
}

/// `POST …/conversaciones/{c}/pasar`: con [`ComandosChats::pasar`].
pub(crate) async fn pasar<C: ComandosChats>(
    State(c): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<PasarDto>,
) -> Result<Json<ChatEstadoDto>, ErrorHttp> {
    let (e, chat) = ids(r);
    Ok(Json(
        c.pasar(&actor, e, chat, d.into()).await.map_err(a_http)?.into(),
    ))
}

/// `POST …/conversaciones/{c}/devolver-al-bot`: con [`ComandosChats::devolver_al_bot`].
pub(crate) async fn devolver_al_bot<C: ComandosChats>(
    State(c): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<ChatEstadoDto>, ErrorHttp> {
    let (e, chat) = ids(r);
    Ok(Json(
        c.devolver_al_bot(&actor, e, chat).await.map_err(a_http)?.into(),
    ))
}

/// `POST …/conversaciones/{c}/resolver`: con [`ComandosChats::resolver`]; exige `motivo`.
pub(crate) async fn resolver<C: ComandosChats>(
    State(c): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<ResolverDto>,
) -> Result<Json<ChatEstadoDto>, ErrorHttp> {
    let (e, chat) = ids(r);
    Ok(Json(
        c.resolver(&actor, e, chat, d.into())
            .await
            .map_err(a_http)?
            .into(),
    ))
}

/// `POST …/conversaciones/{c}/notas`: con [`ComandosChats::anotar`]; 201.
pub(crate) async fn anotar<C: ComandosChats>(
    State(c): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<NotaEntradaDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let (e, chat) = ids(r);
    let n = c.anotar(&actor, e, chat, d.into()).await.map_err(a_http)?;
    Ok((StatusCode::CREATED, Json(NotaDto::from(n))))
}

/// `POST …/conversaciones/{c}/leido`: con [`ComandosChats::marcar_leido`]; 204.
pub(crate) async fn marcar_leido<C: ComandosChats>(
    State(c): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
) -> Result<StatusCode, ErrorHttp> {
    let (e, chat) = ids(r);
    c.marcar_leido(&actor, e, chat).await.map_err(a_http)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /v1/empresas/{e}/mensajes/{m}/reenviar`: con [`ComandosChats::reenviar`]; devuelve el mensaje, otra vez en la cola.
pub(crate) async fn reenviar<C: ComandosChats>(
    State(c): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, mensaje)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<MensajeDto>, ErrorHttp> {
    let m = c
        .reenviar(&actor, EmpresaId::desde(empresa), MensajeId::desde(mensaje))
        .await
        .map_err(a_http)?;
    Ok(Json(m.into()))
}
