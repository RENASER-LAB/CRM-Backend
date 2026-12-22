//! Handlers de las consultas de publicaciones (`GET`): cada uno llama a [`ConsultasPublicaciones`].

use crate::dto::{FiltroPublicacionesDto, PaginaDto, PedidoEstadoDto, PublicacionDto};
use crate::error::consulta_a_http;
use axum::Json;
use axum::extract::State;
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use kernel::EmpresaId;
use plataforma::http::{ActorActual, ConsultaValida, ErrorHttp, RutaValida};
use publicaciones_application::ports::inbound::{
    ConsultaImagen, ConsultasPedidos, ConsultasPublicaciones, FiltroPublicaciones,
};
use publicaciones_application::ports::outbound::PublicacionId;
use std::sync::Arc;
use uuid::Uuid;

/// `GET …/publicaciones`: una página con [`ConsultasPublicaciones::listar`], de la más nueva a la más vieja. El cursor
/// `despues` mal escrito es un dato inválido (422).
pub(crate) async fn listar<Q: ConsultasPublicaciones>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(f): ConsultaValida<FiltroPublicacionesDto>,
) -> Result<Json<PaginaDto>, ErrorHttp> {
    let despues = f
        .despues()
        .map_err(|motivo| ErrorHttp::dato_invalido("despues", motivo))?;
    let filtro = FiltroPublicaciones {
        estado: f.estado(),
        despues,
        limite: f.limite(),
    };
    Ok(Json(
        consultas
            .listar(&actor, EmpresaId::desde(empresa), filtro)
            .await
            .map_err(consulta_a_http)?
            .into(),
    ))
}

/// `GET …/publicaciones/{publicacion_id}`: una publicación con [`ConsultasPublicaciones::ver`].
pub(crate) async fn ver<Q: ConsultasPublicaciones>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, publicacion)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<PublicacionDto>, ErrorHttp> {
    Ok(Json(
        consultas
            .ver(
                &actor,
                EmpresaId::desde(empresa),
                PublicacionId::desde(publicacion),
            )
            .await
            .map_err(consulta_a_http)?
            .into(),
    ))
}

/// `GET …/publicaciones/pedidos/{trabajo_id}`: cómo va el pedido con [`ConsultasPedidos::ver_pedido`] (el `trabajo` que devolvió
/// el `POST …/pedidos`). El de otra empresa o inexistente es 404.
pub(crate) async fn ver_pedido<T: ConsultasPedidos>(
    State(pedidos): State<Arc<T>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, trabajo)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<PedidoEstadoDto>, ErrorHttp> {
    Ok(Json(
        pedidos
            .ver_pedido(&actor, EmpresaId::desde(empresa), trabajo)
            .await
            .map_err(consulta_a_http)?
            .into(),
    ))
}

/// `GET …/publicaciones/{publicacion_id}/laminas/{orden}/imagen`: la imagen con [`ConsultaImagen::imagen`]. El tipo lo fija el servidor, con
/// `nosniff`, y no se guarda en ninguna caché, igual que las capturas de pago.
pub(crate) async fn imagen<I: ConsultaImagen>(
    State(imagenes): State<Arc<I>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, publicacion, orden)): RutaValida<(Uuid, Uuid, u16)>,
) -> Result<Response, ErrorHttp> {
    let i = imagenes
        .imagen(
            &actor,
            EmpresaId::desde(empresa),
            PublicacionId::desde(publicacion),
            orden,
        )
        .await
        .map_err(consulta_a_http)?;
    let cabeceras = [
        (header::CONTENT_TYPE, HeaderValue::from_static(i.mime)),
        (
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ),
        (
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        ),
    ];
    Ok((cabeceras, i.bytes).into_response())
}
