//! Contrato del editor manual de la landing.
use super::{
    ActorActual, Arc, Deserialize, ErrorHttp, Json, JsonValido, Puertos, RutaValida, Serialize, Servicio,
    State, Uuid, destino, traducir,
};
use generador_application::Ajustes;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edicion {
    version: i32,
    ajustes: Ajustes,
}

/// Entrega ajustes sin cambios de estado a quienes pueden ver la campaña.
pub(super) async fn leer<P: Puertos>(
    State(s): State<Arc<Servicio<P>>>,
    ActorActual(a): ActorActual,
    RutaValida((e, c)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<Edicion>, ErrorHttp> {
    let (version, ajustes) = s.ajustes(&a, destino(e, c)).await.map_err(traducir)?;
    Ok(Json(Edicion { version, ajustes }))
}

/// Devuelve la edición confirmada sin volver a leer la de otro editor.
pub(super) async fn guardar<P: Puertos>(
    State(s): State<Arc<Servicio<P>>>,
    ActorActual(a): ActorActual,
    RutaValida((e, c)): RutaValida<(Uuid, Uuid)>,
    JsonValido(mut p): JsonValido<Edicion>,
) -> Result<Json<Edicion>, ErrorHttp> {
    s.editar_ajustes(&a, destino(e, c), p.version, &p.ajustes)
        .await
        .map_err(traducir)?;
    p.version += 1;
    Ok(Json(p))
}
