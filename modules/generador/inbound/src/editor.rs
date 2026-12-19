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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Fotos {
    clave: Uuid,
    ponente_id: Uuid,
    cantidad: u8,
    #[serde(default)]
    referencias: Vec<Uuid>,
    #[serde(default)]
    indicaciones: String,
}

/// El pedido identifica al ponente, nunca un archivo sin comprobar.
pub(super) async fn pedir_fotos<P: Puertos>(
    State(s): State<Arc<Servicio<P>>>,
    ActorActual(a): ActorActual,
    RutaValida((e, c)): RutaValida<(Uuid, Uuid)>,
    JsonValido(p): JsonValido<Fotos>,
) -> Result<impl super::IntoResponse, ErrorHttp> {
    let seleccion = super::Seleccion {
        ponentes: vec![p.ponente_id],
        fotos: p.referencias,
        indicaciones: p.indicaciones,
        cantidad_fotos_ia: Some(p.cantidad),
        ..Default::default()
    };
    let t = s
        .pedir(&a, destino(e, c), p.clave, super::Accion::Generar(seleccion))
        .await
        .map_err(traducir)?;
    Ok((super::StatusCode::ACCEPTED, super::ficha(t)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Aprobar {
    trabajo_id: Uuid,
}

#[derive(Serialize)]
pub(super) struct Foto {
    recurso_id: Uuid,
}

/// La respuesta devuelve el recurso apto para el siguiente pedido de generación.
pub(super) async fn aprobar<P: Puertos>(
    State(s): State<Arc<Servicio<P>>>,
    ActorActual(a): ActorActual,
    RutaValida((e, c, id)): RutaValida<(Uuid, Uuid, Uuid)>,
    JsonValido(p): JsonValido<Aprobar>,
) -> Result<Json<Foto>, ErrorHttp> {
    let recurso_id = s
        .aprobar_foto(&a, destino(e, c), p.trabajo_id, id)
        .await
        .map_err(traducir)?;
    Ok(Json(Foto { recurso_id }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Cuestionario {
    campana_id: Uuid,
    #[serde(default)]
    indicaciones: String,
    filtro: bool,
}

/// Devuelve los campos que se pueden revisar y guardar mediante el PUT habitual de la landing.
pub(super) async fn proponer<P: Puertos>(
    State(s): State<Arc<Servicio<P>>>,
    ActorActual(a): ActorActual,
    RutaValida(e): RutaValida<Uuid>,
    JsonValido(p): JsonValido<Cuestionario>,
) -> Result<Json<generador_application::cuestionario::Propuesta>, ErrorHttp> {
    Ok(Json(
        s.proponer(&a, destino(e, p.campana_id), &p.indicaciones, p.filtro)
            .await
            .map_err(traducir)?,
    ))
}
