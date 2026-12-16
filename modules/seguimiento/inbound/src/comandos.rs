//! Handlers de los comandos de seguimiento (`POST` y `PATCH`): cada uno llama a un caso de uso de [`ComandosSeguimiento`].

use crate::dto::{
    CambiarAsesorDto, CrearOportunidadDto, InteraccionDto, MoverDeEtapaDto, OportunidadCreadaDto,
    OportunidadDto, RegistrarInteraccionDto, TareaHechaDto,
};
use crate::error::a_http;
use axum::Json;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use kernel::{EmpresaId, OportunidadId, TareaId};
use plataforma::http::{ActorActual, ErrorHttp, JsonValido, RutaValida};
use seguimiento_application::ComandosSeguimiento;
use std::sync::Arc;
use uuid::Uuid;

/// `POST …/oportunidades`: abre una oportunidad con [`ComandosSeguimiento::crear`] y responde 201 con `Location` a su ficha.
pub(crate) async fn crear<C: ComandosSeguimiento>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    JsonValido(d): JsonValido<CrearOportunidadDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let r = comandos
        .crear(&actor, EmpresaId::desde(empresa), d.into())
        .await
        .map_err(a_http)?;
    let ubicacion = format!(
        "/v1/empresas/{empresa}/seguimiento/oportunidades/{}",
        r.oportunidad.id
    );
    Ok((
        StatusCode::CREATED,
        [(header::LOCATION, ubicacion)],
        Json(OportunidadCreadaDto::from(r)),
    ))
}

/// `PATCH …/oportunidades/{o}/etapa`: pasa a otra etapa con [`ComandosSeguimiento::mover_de_etapa`]; exige `version`.
pub(crate) async fn mover_de_etapa<C: ComandosSeguimiento>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, oportunidad)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<MoverDeEtapaDto>,
) -> Result<Json<OportunidadDto>, ErrorHttp> {
    let o = comandos
        .mover_de_etapa(
            &actor,
            EmpresaId::desde(empresa),
            OportunidadId::desde(oportunidad),
            d.into(),
        )
        .await
        .map_err(a_http)?;
    Ok(Json(o.into()))
}

/// `PATCH …/oportunidades/{o}/asesor`: cambia quién atiende con [`ComandosSeguimiento::cambiar_asesor`]; exige `version`.
pub(crate) async fn cambiar_asesor<C: ComandosSeguimiento>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, oportunidad)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<CambiarAsesorDto>,
) -> Result<Json<OportunidadDto>, ErrorHttp> {
    let o = comandos
        .cambiar_asesor(
            &actor,
            EmpresaId::desde(empresa),
            OportunidadId::desde(oportunidad),
            d.into(),
        )
        .await
        .map_err(a_http)?;
    Ok(Json(o.into()))
}

/// `POST …/tareas/{t}/hecha`: marca la tarea con [`ComandosSeguimiento::marcar_tarea_hecha`]; repetirlo no cambia nada.
pub(crate) async fn marcar_tarea_hecha<C: ComandosSeguimiento>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, tarea)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<TareaHechaDto>, ErrorHttp> {
    let t = comandos
        .marcar_tarea_hecha(&actor, EmpresaId::desde(empresa), TareaId::desde(tarea))
        .await
        .map_err(a_http)?;
    Ok(Json(t.into()))
}

/// `POST …/interacciones`: anota una llamada, una nota o un correo con [`ComandosSeguimiento::registrar_interaccion`] y
/// responde 201.
pub(crate) async fn registrar_interaccion<C: ComandosSeguimiento>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    JsonValido(d): JsonValido<RegistrarInteraccionDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let i = comandos
        .registrar_interaccion(&actor, EmpresaId::desde(empresa), d.into())
        .await
        .map_err(a_http)?;
    Ok((StatusCode::CREATED, Json(InteraccionDto::from(i))))
}
