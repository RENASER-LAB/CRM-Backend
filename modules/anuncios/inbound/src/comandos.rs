//! Handlers de los comandos de anuncios: cada uno llama a [`ComandosAnuncios`] y responde la vista guardada.

use crate::dto::{CambiarCuentaDto, CrearCuentaDto, CrearRecursoDto, CuentaRespuesta, RecursoRespuesta};
use crate::error::a_http;
use anuncios_api::CuentaAnunciosId;
use anuncios_application::ComandosAnuncios;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use kernel::{EmpresaId, MarcaId};
use plataforma::http::{ActorActual, ErrorHttp, JsonValido, RutaValida};
use std::sync::Arc;
use uuid::Uuid;

/// `POST …/anuncios/cuentas`: registra la cuenta con [`ComandosAnuncios::crear_cuenta`] (201).
pub(crate) async fn crear_cuenta<C: ComandosAnuncios>(
    State(c): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    JsonValido(d): JsonValido<CrearCuentaDto>,
) -> Result<(StatusCode, Json<CuentaRespuesta>), ErrorHttp> {
    let v = c
        .crear_cuenta(&actor, EmpresaId::desde(empresa), d.into())
        .await
        .map_err(a_http)?;
    Ok((StatusCode::CREATED, Json(v.into())))
}

/// `PATCH …/anuncios/cuentas/{a}`: cambia nombre, estado o Pixel con [`ComandosAnuncios::cambiar_cuenta`].
pub(crate) async fn cambiar_cuenta<C: ComandosAnuncios>(
    State(c): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, cuenta)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<CambiarCuentaDto>,
) -> Result<Json<CuentaRespuesta>, ErrorHttp> {
    let pedido = d
        .a_pedido()
        .map_err(|campo| ErrorHttp::dato_invalido(campo, "conectada o desconectada"))?;
    let v = c
        .cambiar_cuenta(
            &actor,
            EmpresaId::desde(empresa),
            CuentaAnunciosId::desde(cuenta),
            pedido,
        )
        .await
        .map_err(a_http)?;
    Ok(Json(v.into()))
}

/// `POST …/marcas/{m}/recursos`: registra un Pixel o un texto de la marca con [`ComandosAnuncios::crear_recurso`] (201).
pub(crate) async fn crear_recurso<C: ComandosAnuncios>(
    State(c): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, marca)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<CrearRecursoDto>,
) -> Result<(StatusCode, Json<RecursoRespuesta>), ErrorHttp> {
    let v = c
        .crear_recurso(&actor, EmpresaId::desde(empresa), MarcaId::desde(marca), d.into())
        .await
        .map_err(a_http)?;
    Ok((StatusCode::CREATED, Json(v.into())))
}
