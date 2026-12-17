//! Handlers de los comandos de invitaciones (`POST`): cada uno llama a un caso de uso de [`ComandosInvitaciones`].

use super::dto::{AceptadaDto, AceptarDto, InvitacionDto, InvitarDto};
use super::error::a_http;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use kernel::EmpresaId;
use plataforma::http::{ActorActual, CorreoVerificadoActual, ErrorHttp, JsonValido, RutaValida};
use std::sync::Arc;
use usuarios_application::{ComandosInvitaciones, InvitacionId};
use uuid::Uuid;

/// `POST …/invitaciones`: invita con [`ComandosInvitaciones::invitar`] y responde 201 con la invitación (sin el token).
pub(crate) async fn invitar<C: ComandosInvitaciones>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    JsonValido(d): JsonValido<InvitarDto>,
) -> Result<(StatusCode, Json<InvitacionDto>), ErrorHttp> {
    let i = comandos
        .invitar(&actor, EmpresaId::desde(empresa), d.into())
        .await
        .map_err(a_http)?;
    Ok((StatusCode::CREATED, Json(i.into())))
}

/// `POST …/invitaciones/{invitacion_id}/reenviar`: token nuevo y otro correo, con [`ComandosInvitaciones::reenviar`].
pub(crate) async fn reenviar<C: ComandosInvitaciones>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, invitacion)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<InvitacionDto>, ErrorHttp> {
    let i = comandos
        .reenviar(&actor, EmpresaId::desde(empresa), InvitacionId::desde(invitacion))
        .await
        .map_err(a_http)?;
    Ok(Json(i.into()))
}

/// `POST …/invitaciones/{invitacion_id}/anular`: la deja anulada, sin borrarla, con [`ComandosInvitaciones::anular`].
pub(crate) async fn anular<C: ComandosInvitaciones>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, invitacion)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<InvitacionDto>, ErrorHttp> {
    let i = comandos
        .anular(&actor, EmpresaId::desde(empresa), InvitacionId::desde(invitacion))
        .await
        .map_err(a_http)?;
    Ok(Json(i.into()))
}

/// `POST /v1/invitaciones/aceptar`: acepta con [`ComandosInvitaciones::aceptar`], con el correo verificado de la sesión. El
/// extractor del actor exige la sesión aunque aceptar no use sus permisos (quien acepta todavía no es de ninguna empresa).
pub(crate) async fn aceptar<C: ComandosInvitaciones>(
    State(comandos): State<Arc<C>>,
    ActorActual(_): ActorActual,
    CorreoVerificadoActual(correo): CorreoVerificadoActual,
    JsonValido(d): JsonValido<AceptarDto>,
) -> Result<Json<AceptadaDto>, ErrorHttp> {
    let a = comandos
        .aceptar(correo.as_deref(), &d.token)
        .await
        .map_err(a_http)?;
    Ok(Json(a.into()))
}
