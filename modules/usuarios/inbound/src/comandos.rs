//! Handlers de los comandos de usuarios (`POST`, `PATCH` y `PUT`): cada uno llama a un caso de uso de
//! [`ComandosUsuarios`]. El `PUT` cambia los permisos de un rol.

use crate::dto::{AgregarDto, CambiarPermisosDto, CambiarRolDto, MarcasDto, MiembroDto, PermisosRolDto};
use crate::error::a_http;
use crate::ids;
use axum::Json;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use kernel::{EmpresaId, RolId};
use plataforma::http::{ActorActual, ErrorHttp, JsonValido, RutaValida};
use std::sync::Arc;
use usuarios_application::{ComandosMarcasDePersona, ComandosUsuarios};
use uuid::Uuid;

/// `POST …/usuarios`: suma una persona con [`ComandosUsuarios::agregar`] y responde 201 con `Location`.
pub(crate) async fn agregar<C: ComandosUsuarios>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    JsonValido(d): JsonValido<AgregarDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let m = comandos
        .agregar(&actor, EmpresaId::desde(empresa), d.into())
        .await
        .map_err(a_http)?;
    let ubicacion = format!("/v1/empresas/{empresa}/usuarios/{}", m.usuario_id);
    Ok((
        StatusCode::CREATED,
        [(header::LOCATION, ubicacion)],
        Json(MiembroDto::from(m)),
    ))
}

/// `PATCH …/usuarios/{usuario_id}`: cambia el rol con [`ComandosUsuarios::cambiar_rol`]; exige `version`.
pub(crate) async fn cambiar_rol<C: ComandosUsuarios>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<CambiarRolDto>,
) -> Result<Json<MiembroDto>, ErrorHttp> {
    let (e, u) = ids(r);
    Ok(Json(
        comandos
            .cambiar_rol(&actor, e, u, d.into())
            .await
            .map_err(a_http)?
            .into(),
    ))
}

/// `PUT …/roles/{rol_id}/permisos`: deja al rol con esos permisos con [`ComandosUsuarios::cambiar_permisos`]; exige
/// `version`. El rol Administrador responde 422 `rol_protegido`.
pub(crate) async fn cambiar_permisos<C: ComandosUsuarios>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, rol)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<CambiarPermisosDto>,
) -> Result<Json<PermisosRolDto>, ErrorHttp> {
    let r = comandos
        .cambiar_permisos(&actor, EmpresaId::desde(empresa), RolId::desde(rol), d.into())
        .await
        .map_err(a_http)?;
    Ok(Json(r.into()))
}

/// `POST …/suspender`: con [`ComandosUsuarios::suspender`]; repetirlo no cambia nada.
pub(crate) async fn suspender<C: ComandosUsuarios>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<MiembroDto>, ErrorHttp> {
    let (e, u) = ids(r);
    Ok(Json(
        comandos.suspender(&actor, e, u).await.map_err(a_http)?.into(),
    ))
}

/// `POST …/activar`: con [`ComandosUsuarios::activar`].
pub(crate) async fn activar<C: ComandosUsuarios>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<MiembroDto>, ErrorHttp> {
    let (e, u) = ids(r);
    Ok(Json(comandos.activar(&actor, e, u).await.map_err(a_http)?.into()))
}

/// `PUT …/usuarios/{usuario_id}/marcas`: deja a la persona con esas marcas con [`ComandosMarcasDePersona::asignar_marcas`];
/// repetirlo da lo mismo. Una marca de otra empresa o archivada responde 422.
pub(crate) async fn asignar_marcas<C: ComandosMarcasDePersona>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<MarcasDto>,
) -> Result<Json<MarcasDto>, ErrorHttp> {
    let (e, u) = ids(r);
    let marcas = comandos
        .asignar_marcas(&actor, e, u, d.into())
        .await
        .map_err(a_http)?;
    Ok(Json(marcas.into()))
}
