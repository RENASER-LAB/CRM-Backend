//! Adaptador HTTP de empresas: lee el pedido, llama a un caso de uso y arma la respuesta (ARCH-02). No toca la base
//! ni el dominio: solo el puerto de entrada de `empresas-application`.

mod dto;

use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use dto::{CrearDto, EditarDto, EmpresaDto, FiltroDto, PaginaDto};
use empresas_application::{CasosEmpresas, ErrorEmpresas};
use kernel::EmpresaId;
use plataforma::http::{ActorActual, ConsultaValida, ErrorHttp, JsonValido, RutaValida};
use std::sync::Arc;
use uuid::Uuid;

/// Las rutas de empresas bajo `/v1/empresas`, con los casos de uso que les pasa `apps/api`.
pub fn rutas<C: CasosEmpresas + 'static>(casos: Arc<C>) -> Router {
    Router::new()
        .route("/v1/empresas", post(crear::<C>).get(listar::<C>))
        .route("/v1/empresas/{id}", get(ver::<C>).patch(editar::<C>))
        .route("/v1/empresas/{id}/suspender", post(suspender::<C>))
        .route("/v1/empresas/{id}/activar", post(activar::<C>))
        .with_state(casos)
}

/// `POST /v1/empresas`: crea con [`CasosEmpresas::crear`] y responde 201 con `Location`.
async fn crear<C: CasosEmpresas>(
    State(casos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    JsonValido(d): JsonValido<CrearDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let e = casos.crear(&actor, d.into()).await.map_err(a_http)?;
    let ubicacion = format!("/v1/empresas/{}", e.id);
    Ok((
        StatusCode::CREATED,
        [(header::LOCATION, ubicacion)],
        Json(EmpresaDto::from(e)),
    ))
}

/// `GET /v1/empresas`: una página con [`CasosEmpresas::listar`].
async fn listar<C: CasosEmpresas>(
    State(casos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    ConsultaValida(f): ConsultaValida<FiltroDto>,
) -> Result<Json<PaginaDto>, ErrorHttp> {
    Ok(Json(casos.listar(&actor, f.into()).await.map_err(a_http)?.into()))
}

/// `GET /v1/empresas/{id}`: una empresa con [`CasosEmpresas::ver`].
async fn ver<C: CasosEmpresas>(
    State(casos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(id): RutaValida<Uuid>,
) -> Result<Json<EmpresaDto>, ErrorHttp> {
    Ok(Json(
        casos
            .ver(&actor, EmpresaId::desde(id))
            .await
            .map_err(a_http)?
            .into(),
    ))
}

/// `PATCH /v1/empresas/{id}`: edita con [`CasosEmpresas::editar`]; exige `version`.
async fn editar<C: CasosEmpresas>(
    State(casos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(id): RutaValida<Uuid>,
    JsonValido(d): JsonValido<EditarDto>,
) -> Result<Json<EmpresaDto>, ErrorHttp> {
    Ok(Json(
        casos
            .editar(&actor, EmpresaId::desde(id), d.into())
            .await
            .map_err(a_http)?
            .into(),
    ))
}

/// `POST /v1/empresas/{id}/suspender`: con [`CasosEmpresas::suspender`]; repetirlo no cambia nada.
async fn suspender<C: CasosEmpresas>(
    State(casos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(id): RutaValida<Uuid>,
) -> Result<Json<EmpresaDto>, ErrorHttp> {
    Ok(Json(
        casos
            .suspender(&actor, EmpresaId::desde(id))
            .await
            .map_err(a_http)?
            .into(),
    ))
}

/// `POST /v1/empresas/{id}/activar`: con [`CasosEmpresas::activar`].
async fn activar<C: CasosEmpresas>(
    State(casos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(id): RutaValida<Uuid>,
) -> Result<Json<EmpresaDto>, ErrorHttp> {
    Ok(Json(
        casos
            .activar(&actor, EmpresaId::desde(id))
            .await
            .map_err(a_http)?
            .into(),
    ))
}

/// Traduce el error del caso de uso a su código HTTP y a un mensaje en español.
fn a_http(e: ErrorEmpresas) -> ErrorHttp {
    match e {
        ErrorEmpresas::DatoInvalido(d) => ErrorHttp::dato_invalido(d.campo, d.motivo),
        ErrorEmpresas::NoExiste => ErrorHttp::no_existe("La empresa no existe."),
        ErrorEmpresas::SlugRepetido => ErrorHttp::conflicto("ya_existe", "Ya hay una empresa con ese slug."),
        ErrorEmpresas::RucRepetido => ErrorHttp::conflicto("ya_existe", "Ya hay una empresa con ese RUC."),
        ErrorEmpresas::ConflictoVersion => ErrorHttp::conflicto(
            "conflicto_version",
            "La empresa cambió desde que la leíste. Vuelve a leerla y repite el cambio.",
        ),
        ErrorEmpresas::SinPermiso => ErrorHttp::sin_permiso(),
        ErrorEmpresas::Almacen(a) => a.into(),
    }
}
