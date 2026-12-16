//! Handlers de la API del bot externo (`/v1/bot/empresas/{e}/…`): cada uno llama a [`ComandosBot`] con la cuenta de servicio
//! que dejó el middleware `exigir_bot` de identidad ([`BotActual`]). De la cuenta salen la empresa y el número con los que
//! trabaja el caso de uso; la empresa de la ruta solo se compara con la suya.

use crate::dto::{
    CalificacionEntradaDto, ChatEstadoDto, ConfirmacionDto, EntranteDto, EntranteRegistradoDto, EntregaDto,
    LoteDto, MensajeDelBotDto, MensajeDelBotRegistradoDto, PedirPaseDto, SalidaDto,
};
use crate::error::a_http;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use conversaciones_application::ComandosBot;
use kernel::{ConversacionId, EmpresaId, MensajeId};
use plataforma::http::{BotActual, ConsultaValida, ErrorHttp, JsonValido, RutaValida};
use serde::Serialize;
use std::sync::Arc;
use uuid::Uuid;

/// Responde 201 si se creó algo nuevo y 200 si el mensaje ya estaba (idempotencia por `id_externo`).
fn estado_de(duplicado: bool) -> StatusCode {
    if duplicado {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    }
}

/// `POST …/mensajes-entrantes`: registra el mensaje del contacto con [`ComandosBot::recibir_mensaje`].
pub(crate) async fn recibir<B: ComandosBot>(
    State(b): State<Arc<B>>,
    BotActual(cuenta): BotActual,
    RutaValida(empresa): RutaValida<Uuid>,
    JsonValido(d): JsonValido<EntranteDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let r = b
        .recibir_mensaje(&cuenta, EmpresaId::desde(empresa), d.into())
        .await
        .map_err(a_http)?;
    Ok((estado_de(r.duplicado), Json(EntranteRegistradoDto::from(r))))
}

/// `POST …/conversaciones/{c}/mensajes-del-bot`: con [`ComandosBot::registrar_mensaje_del_bot`].
pub(crate) async fn mensaje_del_bot<B: ComandosBot>(
    State(b): State<Arc<B>>,
    BotActual(cuenta): BotActual,
    RutaValida((empresa, chat)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<MensajeDelBotDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let (id, duplicado) = b
        .registrar_mensaje_del_bot(
            &cuenta,
            EmpresaId::desde(empresa),
            ConversacionId::desde(chat),
            d.into(),
        )
        .await
        .map_err(a_http)?;
    Ok((
        estado_de(duplicado),
        Json(MensajeDelBotRegistradoDto {
            mensaje_id: id.valor(),
            duplicado,
        }),
    ))
}

/// `POST …/conversaciones/{c}/pase`: con [`ComandosBot::pedir_pase`].
pub(crate) async fn pedir_pase<B: ComandosBot>(
    State(b): State<Arc<B>>,
    BotActual(cuenta): BotActual,
    RutaValida((empresa, chat)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<PedirPaseDto>,
) -> Result<Json<ChatEstadoDto>, ErrorHttp> {
    let v = b
        .pedir_pase(
            &cuenta,
            EmpresaId::desde(empresa),
            ConversacionId::desde(chat),
            d.into(),
        )
        .await
        .map_err(a_http)?;
    Ok(Json(v.into()))
}

/// `POST …/conversaciones/{c}/calificacion`: con [`ComandosBot::calificar`]; 204.
pub(crate) async fn calificar<B: ComandosBot>(
    State(b): State<Arc<B>>,
    BotActual(cuenta): BotActual,
    RutaValida((empresa, chat)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<CalificacionEntradaDto>,
) -> Result<StatusCode, ErrorHttp> {
    b.calificar(
        &cuenta,
        EmpresaId::desde(empresa),
        ConversacionId::desde(chat),
        &d.temperatura,
        &d.razon,
    )
    .await
    .map_err(a_http)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Lo que se le responde al bot al arrendar.
#[derive(Serialize)]
pub(crate) struct LoteSalidaDto {
    datos: Vec<SalidaDto>,
}

/// `POST …/cola-salida/arrendar?limite=`: con [`ComandosBot::arrendar_salida`]. Es un `POST` porque arrendar cambia la cola.
pub(crate) async fn arrendar<B: ComandosBot>(
    State(b): State<Arc<B>>,
    BotActual(cuenta): BotActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(l): ConsultaValida<LoteDto>,
) -> Result<Json<LoteSalidaDto>, ErrorHttp> {
    let v = b
        .arrendar_salida(&cuenta, EmpresaId::desde(empresa), l.limite)
        .await
        .map_err(a_http)?;
    Ok(Json(LoteSalidaDto {
        datos: v.into_iter().map(Into::into).collect(),
    }))
}

/// `POST …/cola-salida/{mensaje}/confirmacion`: con [`ComandosBot::confirmar_entrega`]; responde el estado en que quedó.
pub(crate) async fn confirmar<B: ComandosBot>(
    State(b): State<Arc<B>>,
    BotActual(cuenta): BotActual,
    RutaValida((empresa, mensaje)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<ConfirmacionDto>,
) -> Result<Json<EntregaDto>, ErrorHttp> {
    let e = b
        .confirmar_entrega(
            &cuenta,
            EmpresaId::desde(empresa),
            MensajeId::desde(mensaje),
            &d.estado,
            d.id_externo.as_deref(),
        )
        .await
        .map_err(a_http)?;
    let estado = match e {
        conversaciones_api::Entrega::Enviado => "enviado",
        conversaciones_api::Entrega::Entregado => "entregado",
        conversaciones_api::Entrega::Leido => "leido",
        conversaciones_api::Entrega::Fallido => "fallido",
    };
    Ok(Json(EntregaDto { estado }))
}
