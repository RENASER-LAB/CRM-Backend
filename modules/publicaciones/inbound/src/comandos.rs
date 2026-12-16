//! Handler del comando de publicaciones (`POST`): llama a [`PedirPublicaciones`] y responde 202.

use crate::dto::{PedidoAceptadoDto, PedidoDto};
use crate::error::pedido_a_http;
use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use kernel::EmpresaId;
use plataforma::http::{ActorActual, ErrorHttp, JsonValido, RutaValida};
use publicaciones_application::ports::inbound::PedirPublicaciones;
use std::sync::Arc;
use uuid::Uuid;

/// Cabecera que identifica el pedido. La pone el cliente para poder reintentar sin duplicar; si no, la capa de `plataforma`
/// pone una nueva en cada pedido (y entonces cada pedido es distinto).
const CABECERA_PEDIDO: &str = "x-request-id";

/// `POST …/publicaciones/pedidos`: valida el cuerpo, toma el id del pedido de [`CABECERA_PEDIDO`] y llama a
/// [`PedirPublicaciones::pedir_publicacion`]. Responde 202 con el id del trabajo: la publicación la produce el trabajador
/// después. Repetir el mismo `x-request-id` devuelve el mismo trabajo.
pub(crate) async fn pedir<P: PedirPublicaciones>(
    State(caso): State<Arc<P>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    cabeceras: HeaderMap,
    JsonValido(cuerpo): JsonValido<PedidoDto>,
) -> Result<(StatusCode, Json<PedidoAceptadoDto>), ErrorHttp> {
    let id_pedido = cabeceras
        .get(CABECERA_PEDIDO)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let trabajo = caso
        .pedir_publicacion(&actor, EmpresaId::desde(empresa), cuerpo.a_datos(id_pedido))
        .await
        .map_err(pedido_a_http)?;
    Ok((StatusCode::ACCEPTED, Json(PedidoAceptadoDto { trabajo })))
}
