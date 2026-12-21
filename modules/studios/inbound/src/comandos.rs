//! Handlers de los comandos de Studios (`POST` y `PUT`): cada uno valida el cuerpo, llama a [`ComandosStudios`] y responde. Pedir
//! responde 202 porque el video lo produce el trabajador después. Las lecturas están en `consultas`.

use crate::dto::{AprobarDto, DevolverDto, MaterialDto, PedidoDto, PerfilDto};
use crate::error::a_http;
use crate::vistas::{MaterialRegistradoDto, ProduccionAceptadaDto};
use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use kernel::{EmpresaId, MarcaId};
use plataforma::http::{ActorActual, ErrorHttp, JsonValido, RutaValida};
use std::sync::Arc;
use studios_application::ports::inbound::ComandosStudios;
use uuid::Uuid;

/// Cabeceras que identifican el pedido, en este orden: la del cliente y la que pone la capa de `plataforma` en cada pedido.
const CABECERAS_CLAVE: [&str; 2] = ["idempotency-key", "x-request-id"];

/// La clave idempotente del pedido: `Idempotency-Key` y, si falta, `x-request-id`. Repetirla no duplica la producción.
fn clave(cabeceras: &HeaderMap) -> String {
    CABECERAS_CLAVE
        .iter()
        .find_map(|c| cabeceras.get(*c).and_then(|v| v.to_str().ok()))
        .unwrap_or_default()
        .to_owned()
}

/// `POST …/studios/producciones`: llama a [`ComandosStudios::pedir`] y responde 202 con el id y el estado. La misma clave
/// devuelve la misma producción (041-R1).
pub(crate) async fn pedir<C: ComandosStudios>(
    State(caso): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    cabeceras: HeaderMap,
    JsonValido(cuerpo): JsonValido<PedidoDto>,
) -> Result<(StatusCode, Json<ProduccionAceptadaDto>), ErrorHttp> {
    let r = caso
        .pedir(
            &actor,
            EmpresaId::desde(empresa),
            cuerpo.a_datos(clave(&cabeceras)),
        )
        .await
        .map_err(a_http)?;
    Ok((StatusCode::ACCEPTED, Json(r.into())))
}

/// `POST …/producciones/{id}/cancelar`: llama a [`ComandosStudios::cancelar`].
pub(crate) async fn cancelar<C: ComandosStudios>(
    State(caso): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, id)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<ProduccionAceptadaDto>, ErrorHttp> {
    let r = caso
        .cancelar(&actor, EmpresaId::desde(empresa), id)
        .await
        .map_err(a_http)?;
    Ok(Json(r.into()))
}

/// `POST …/producciones/{id}/aprobar`: llama a [`ComandosStudios::aprobar`] con la versión que la persona vio.
pub(crate) async fn aprobar<C: ComandosStudios>(
    State(caso): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, id)): RutaValida<(Uuid, Uuid)>,
    JsonValido(cuerpo): JsonValido<AprobarDto>,
) -> Result<Json<ProduccionAceptadaDto>, ErrorHttp> {
    let r = caso
        .aprobar(&actor, EmpresaId::desde(empresa), id, cuerpo.version)
        .await
        .map_err(a_http)?;
    Ok(Json(r.into()))
}

/// `POST …/producciones/{id}/devolver`: llama a [`ComandosStudios::devolver`] con la versión y la nota; vuelve a la cola.
pub(crate) async fn devolver<C: ComandosStudios>(
    State(caso): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, id)): RutaValida<(Uuid, Uuid)>,
    JsonValido(cuerpo): JsonValido<DevolverDto>,
) -> Result<Json<ProduccionAceptadaDto>, ErrorHttp> {
    let r = caso
        .devolver(&actor, EmpresaId::desde(empresa), id, cuerpo.version, cuerpo.nota)
        .await
        .map_err(a_http)?;
    Ok(Json(r.into()))
}

/// `POST …/studios/materiales`: llama a [`ComandosStudios::registrar_material`]; 201 si es nuevo y 200 si ya estaba.
pub(crate) async fn registrar_material<C: ComandosStudios>(
    State(caso): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    JsonValido(cuerpo): JsonValido<MaterialDto>,
) -> Result<(StatusCode, Json<MaterialRegistradoDto>), ErrorHttp> {
    let r = caso
        .registrar_material(&actor, EmpresaId::desde(empresa), cuerpo.into())
        .await
        .map_err(a_http)?;
    let estado = if r.nuevo {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((estado, Json(r.into())))
}

/// `PUT …/marcas/{marca_id}/perfil`: llama a [`ComandosStudios::guardar_perfil`]; 204 sin cuerpo.
pub(crate) async fn guardar_perfil<C: ComandosStudios>(
    State(caso): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, marca)): RutaValida<(Uuid, Uuid)>,
    JsonValido(cuerpo): JsonValido<PerfilDto>,
) -> Result<StatusCode, ErrorHttp> {
    caso.guardar_perfil(
        &actor,
        EmpresaId::desde(empresa),
        MarcaId::desde(marca),
        cuerpo.into(),
    )
    .await
    .map_err(a_http)?;
    Ok(StatusCode::NO_CONTENT)
}
