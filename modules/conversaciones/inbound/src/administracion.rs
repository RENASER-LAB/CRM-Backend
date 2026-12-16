//! Handlers de la administración (`POST` y `PATCH`): cada uno llama a un caso de uso de [`AdministrarChats`] con el actor del
//! pedido. No deciden el permiso (ARCH-02): `chats:administrar` lo exige el caso de uso.

use crate::dto::{
    CanalDto, CrearCanalDto, CrearLineaDto, CrearPlantillaDto, CrearRespuestaDto, EditarCanalDto,
    EditarLineaDto, EditarPlantillaDto, EditarRespuestaDto, LineaSalidaDto, PlantillaDto, RespuestaRapidaDto,
};
use crate::error::a_http;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use conversaciones_application::AdministrarChats;
use kernel::{CanalId, EmpresaId, PlantillaId};
use plataforma::http::{ActorActual, ErrorHttp, JsonValido, RutaValida};
use std::sync::Arc;
use uuid::Uuid;

/// `POST …/lineas`: da de alta un número con [`AdministrarChats::crear_linea`]; 201.
pub(crate) async fn crear_linea<A: AdministrarChats>(
    State(a): State<Arc<A>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    JsonValido(d): JsonValido<CrearLineaDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let v = a
        .crear_linea(&actor, EmpresaId::desde(empresa), d.into())
        .await
        .map_err(a_http)?;
    Ok((StatusCode::CREATED, Json(LineaSalidaDto::from(v))))
}

/// `PATCH …/lineas/{l}`: edita un número con [`AdministrarChats::editar_linea`]; exige `version`.
pub(crate) async fn editar_linea<A: AdministrarChats>(
    State(a): State<Arc<A>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, linea)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<EditarLineaDto>,
) -> Result<Json<LineaSalidaDto>, ErrorHttp> {
    let v = a
        .editar_linea(&actor, EmpresaId::desde(empresa), CanalId::desde(linea), d.into())
        .await
        .map_err(a_http)?;
    Ok(Json(v.into()))
}

/// `POST …/canales`: da de alta un canal de Facebook, Instagram o TikTok con [`AdministrarChats::crear_canal`]; 201.
pub(crate) async fn crear_canal<A: AdministrarChats>(
    State(a): State<Arc<A>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    JsonValido(d): JsonValido<CrearCanalDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let v = a
        .crear_canal(&actor, EmpresaId::desde(empresa), d.into())
        .await
        .map_err(a_http)?;
    Ok((StatusCode::CREATED, Json(CanalDto::from(v))))
}

/// `PATCH …/canales/{c}`: edita un canal con [`AdministrarChats::editar_canal`]; exige `version`.
pub(crate) async fn editar_canal<A: AdministrarChats>(
    State(a): State<Arc<A>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, canal)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<EditarCanalDto>,
) -> Result<Json<CanalDto>, ErrorHttp> {
    let v = a
        .editar_canal(&actor, EmpresaId::desde(empresa), CanalId::desde(canal), d.into())
        .await
        .map_err(a_http)?;
    Ok(Json(v.into()))
}

/// `POST …/plantillas`: con [`AdministrarChats::crear_plantilla`]; 201.
pub(crate) async fn crear_plantilla<A: AdministrarChats>(
    State(a): State<Arc<A>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    JsonValido(d): JsonValido<CrearPlantillaDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let v = a
        .crear_plantilla(&actor, EmpresaId::desde(empresa), d.into())
        .await
        .map_err(a_http)?;
    Ok((StatusCode::CREATED, Json(PlantillaDto::from(v))))
}

/// `PATCH …/plantillas/{p}`: con [`AdministrarChats::editar_plantilla`]; exige `version`.
pub(crate) async fn editar_plantilla<A: AdministrarChats>(
    State(a): State<Arc<A>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, plantilla)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<EditarPlantillaDto>,
) -> Result<Json<PlantillaDto>, ErrorHttp> {
    let v = a
        .editar_plantilla(
            &actor,
            EmpresaId::desde(empresa),
            PlantillaId::desde(plantilla),
            d.into(),
        )
        .await
        .map_err(a_http)?;
    Ok(Json(v.into()))
}

/// `POST …/respuestas-rapidas`: con [`AdministrarChats::crear_respuesta_rapida`]; 201.
pub(crate) async fn crear_respuesta<A: AdministrarChats>(
    State(a): State<Arc<A>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    JsonValido(d): JsonValido<CrearRespuestaDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let v = a
        .crear_respuesta_rapida(&actor, EmpresaId::desde(empresa), d.into())
        .await
        .map_err(a_http)?;
    Ok((StatusCode::CREATED, Json(RespuestaRapidaDto::from(v))))
}

/// `PATCH …/respuestas-rapidas/{r}`: con [`AdministrarChats::editar_respuesta_rapida`]; exige `version`.
pub(crate) async fn editar_respuesta<A: AdministrarChats>(
    State(a): State<Arc<A>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, respuesta)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<EditarRespuestaDto>,
) -> Result<Json<RespuestaRapidaDto>, ErrorHttp> {
    let v = a
        .editar_respuesta_rapida(&actor, EmpresaId::desde(empresa), respuesta, d.into())
        .await
        .map_err(a_http)?;
    Ok(Json(v.into()))
}
