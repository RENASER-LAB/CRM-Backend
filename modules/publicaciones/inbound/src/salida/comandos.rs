//! Handlers de los comandos de aprobar y publicar: leen el cuerpo y la ruta, llaman a [`ComandosSalida`] y responden 200 con cómo
//! quedó la publicación (o las reglas). El `x-request-id` lo usa el caso de uso para no repetir un comando (023-R15).

use super::dto::{
    AprobarDto, DestinosDto, DevolverDto, HoraDto, ReglasDto, RequiereDto, ResultadoDto, RevisarTodoDto,
};
use super::error::a_http;
use axum::Json;
use axum::extract::State;
use kernel::EmpresaId;
use plataforma::http::{ActorActual, ErrorHttp, JsonValido, RutaValida};
use publicaciones_application::ports::inbound::salida::ComandosSalida;
use publicaciones_application::ports::inbound::salida::{DestinoId, PublicacionId};
use std::sync::Arc;
use uuid::Uuid;

type Respuesta = Result<Json<ResultadoDto>, ErrorHttp>;

/// `PUT …/publicaciones/{publicacion_id}/destinos`: con [`ComandosSalida::fijar_destinos`].
pub(crate) async fn fijar_destinos<C: ComandosSalida>(
    State(c): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, publicacion)): RutaValida<(Uuid, Uuid)>,
    JsonValido(cuerpo): JsonValido<DestinosDto>,
) -> Respuesta {
    let (destinos, hora, vistos) = cuerpo.a_entrada();
    let r = c
        .fijar_destinos(
            &actor,
            EmpresaId::desde(empresa),
            PublicacionId::desde(publicacion),
            destinos,
            hora,
            vistos,
        )
        .await
        .map_err(a_http)?;
    Ok(Json(r.into()))
}

/// `POST …/publicaciones/{publicacion_id}/aprobar`: con [`ComandosSalida::aprobar`].
pub(crate) async fn aprobar<C: ComandosSalida>(
    State(c): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, publicacion)): RutaValida<(Uuid, Uuid)>,
    JsonValido(cuerpo): JsonValido<AprobarDto>,
) -> Respuesta {
    let r = c
        .aprobar(
            &actor,
            EmpresaId::desde(empresa),
            PublicacionId::desde(publicacion),
            cuerpo.into(),
        )
        .await
        .map_err(a_http)?;
    Ok(Json(r.into()))
}

/// `POST …/publicaciones/{publicacion_id}/devolver`: con [`ComandosSalida::devolver`].
pub(crate) async fn devolver<C: ComandosSalida>(
    State(c): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, publicacion)): RutaValida<(Uuid, Uuid)>,
    JsonValido(cuerpo): JsonValido<DevolverDto>,
) -> Respuesta {
    let r = c
        .devolver(
            &actor,
            EmpresaId::desde(empresa),
            PublicacionId::desde(publicacion),
            cuerpo.nota,
        )
        .await
        .map_err(a_http)?;
    Ok(Json(r.into()))
}

/// `POST …/publicaciones/{publicacion_id}/salida-directa`: con [`ComandosSalida::salida_directa`].
pub(crate) async fn salida_directa<C: ComandosSalida>(
    State(c): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, publicacion)): RutaValida<(Uuid, Uuid)>,
    JsonValido(cuerpo): JsonValido<HoraDto>,
) -> Respuesta {
    let r = c
        .salida_directa(
            &actor,
            EmpresaId::desde(empresa),
            PublicacionId::desde(publicacion),
            cuerpo.programada_para,
        )
        .await
        .map_err(a_http)?;
    Ok(Json(r.into()))
}

/// `POST …/publicaciones/{publicacion_id}/destinos/{destino_id}/reintentar`: con [`ComandosSalida::reintentar_destino`].
pub(crate) async fn reintentar<C: ComandosSalida>(
    State(c): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, publicacion, destino)): RutaValida<(Uuid, Uuid, Uuid)>,
    JsonValido(cuerpo): JsonValido<HoraDto>,
) -> Respuesta {
    let r = c
        .reintentar_destino(
            &actor,
            EmpresaId::desde(empresa),
            PublicacionId::desde(publicacion),
            DestinoId::desde(destino),
            cuerpo.programada_para,
        )
        .await
        .map_err(a_http)?;
    Ok(Json(r.into()))
}

/// `POST …/publicaciones/{publicacion_id}/destinos/{destino_id}/cancelar`: con [`ComandosSalida::cancelar_destino`]. Sin cuerpo.
pub(crate) async fn cancelar<C: ComandosSalida>(
    State(c): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, publicacion, destino)): RutaValida<(Uuid, Uuid, Uuid)>,
) -> Respuesta {
    let r = c
        .cancelar_destino(
            &actor,
            EmpresaId::desde(empresa),
            PublicacionId::desde(publicacion),
            DestinoId::desde(destino),
        )
        .await
        .map_err(a_http)?;
    Ok(Json(r.into()))
}

/// `PUT …/publicaciones/aprobacion/formatos/{formato}`: con [`ComandosSalida::fijar_formato`].
pub(crate) async fn fijar_formato<C: ComandosSalida>(
    State(c): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, formato)): RutaValida<(Uuid, String)>,
    JsonValido(cuerpo): JsonValido<RequiereDto>,
) -> Result<Json<ReglasDto>, ErrorHttp> {
    let r = c
        .fijar_formato(&actor, EmpresaId::desde(empresa), &formato, cuerpo.requiere)
        .await
        .map_err(a_http)?;
    Ok(Json(r.into()))
}

/// `PUT …/publicaciones/aprobacion/revisar-todo`: con [`ComandosSalida::fijar_revisar_todo`].
pub(crate) async fn fijar_revisar_todo<C: ComandosSalida>(
    State(c): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    JsonValido(cuerpo): JsonValido<RevisarTodoDto>,
) -> Result<Json<ReglasDto>, ErrorHttp> {
    let r = c
        .fijar_revisar_todo(&actor, EmpresaId::desde(empresa), cuerpo.activo)
        .await
        .map_err(a_http)?;
    Ok(Json(r.into()))
}
