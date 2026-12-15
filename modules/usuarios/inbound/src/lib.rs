//! Adaptador HTTP de usuarios: lee el pedido, llama a un caso de uso y arma la respuesta (ARCH-02). Todas las rutas
//! cuelgan de una empresa: `/v1/empresas/{empresa_id}/…`.

mod dto;

use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use dto::{AgregarDto, CambiarRolDto, FiltroDto, MiembroDto, PaginaDto, RolDto};
use kernel::{EmpresaId, UsuarioId};
use plataforma::http::{ActorActual, ConsultaValida, ErrorHttp, JsonValido, RutaValida};
use std::sync::Arc;
use usuarios_application::{CasosUsuarios, ErrorUsuarios};
use uuid::Uuid;

/// Las rutas de personas y roles de una empresa, con los casos de uso que les pasa `apps/api`.
pub fn rutas<C: CasosUsuarios + 'static>(casos: Arc<C>) -> Router {
    Router::new()
        .route("/v1/empresas/{empresa_id}/roles", get(roles::<C>))
        .route(
            "/v1/empresas/{empresa_id}/usuarios",
            post(agregar::<C>).get(listar::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/usuarios/{usuario_id}",
            get(ver::<C>).patch(cambiar_rol::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/usuarios/{usuario_id}/suspender",
            post(suspender::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/usuarios/{usuario_id}/activar",
            post(activar::<C>),
        )
        .with_state(casos)
}

/// Ids de una ruta con empresa y persona.
fn ids((empresa, usuario): (Uuid, Uuid)) -> (EmpresaId, UsuarioId) {
    (EmpresaId::desde(empresa), UsuarioId::desde(usuario))
}

/// `GET …/roles`: los roles de la empresa con [`CasosUsuarios::roles`].
async fn roles<C: CasosUsuarios>(
    State(casos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
) -> Result<Json<Vec<RolDto>>, ErrorHttp> {
    let r = casos
        .roles(&actor, EmpresaId::desde(empresa))
        .await
        .map_err(a_http)?;
    Ok(Json(r.into_iter().map(Into::into).collect()))
}

/// `POST …/usuarios`: suma una persona con [`CasosUsuarios::agregar`] y responde 201 con `Location`.
async fn agregar<C: CasosUsuarios>(
    State(casos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    JsonValido(d): JsonValido<AgregarDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let m = casos
        .agregar(&actor, EmpresaId::desde(empresa), d.into())
        .await
        .map_err(a_http)?;
    let ubicacion = format!("/v1/empresas/{empresa}/usuarios/{}", m.usuario_id);
    Ok((
        StatusCode::CREATED,
        [(header::LOCATION, ubicacion)],
        Json(MiembroDto::from(m)),
    ))
}

/// `GET …/usuarios`: una página con [`CasosUsuarios::listar`].
async fn listar<C: CasosUsuarios>(
    State(casos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(f): ConsultaValida<FiltroDto>,
) -> Result<Json<PaginaDto>, ErrorHttp> {
    Ok(Json(
        casos
            .listar(&actor, EmpresaId::desde(empresa), f.into())
            .await
            .map_err(a_http)?
            .into(),
    ))
}

/// `GET …/usuarios/{usuario_id}`: una persona con [`CasosUsuarios::ver`].
async fn ver<C: CasosUsuarios>(
    State(casos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<MiembroDto>, ErrorHttp> {
    let (e, u) = ids(r);
    Ok(Json(casos.ver(&actor, e, u).await.map_err(a_http)?.into()))
}

/// `PATCH …/usuarios/{usuario_id}`: cambia el rol con [`CasosUsuarios::cambiar_rol`]; exige `version`.
async fn cambiar_rol<C: CasosUsuarios>(
    State(casos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<CambiarRolDto>,
) -> Result<Json<MiembroDto>, ErrorHttp> {
    let (e, u) = ids(r);
    Ok(Json(
        casos
            .cambiar_rol(&actor, e, u, d.into())
            .await
            .map_err(a_http)?
            .into(),
    ))
}

/// `POST …/suspender`: con [`CasosUsuarios::suspender`]; repetirlo no cambia nada.
async fn suspender<C: CasosUsuarios>(
    State(casos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<MiembroDto>, ErrorHttp> {
    let (e, u) = ids(r);
    Ok(Json(casos.suspender(&actor, e, u).await.map_err(a_http)?.into()))
}

/// `POST …/activar`: con [`CasosUsuarios::activar`].
async fn activar<C: CasosUsuarios>(
    State(casos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<MiembroDto>, ErrorHttp> {
    let (e, u) = ids(r);
    Ok(Json(casos.activar(&actor, e, u).await.map_err(a_http)?.into()))
}

/// Traduce el error del caso de uso a su código HTTP y a un mensaje en español.
fn a_http(e: ErrorUsuarios) -> ErrorHttp {
    match e {
        ErrorUsuarios::DatoInvalido(d) => ErrorHttp::dato_invalido(d.campo, d.motivo),
        ErrorUsuarios::EmpresaNoExiste => ErrorHttp::no_existe("La empresa no existe."),
        ErrorUsuarios::EmpresaSuspendida => ErrorHttp::conflicto(
            "empresa_suspendida",
            "La empresa está suspendida: reactívala para hacer cambios.",
        ),
        ErrorUsuarios::NoExiste => ErrorHttp::no_existe("Esa persona no está en la empresa."),
        ErrorUsuarios::YaEsMiembro => ErrorHttp::conflicto("ya_existe", "Esa persona ya está en la empresa."),
        ErrorUsuarios::RolNoExiste => ErrorHttp::dato_invalido("rol_id", "Ese rol no existe en la empresa."),
        ErrorUsuarios::ConflictoVersion => ErrorHttp::conflicto(
            "conflicto_version",
            "La persona cambió desde que la leíste. Vuelve a leerla y repite el cambio.",
        ),
        ErrorUsuarios::SinPermiso => ErrorHttp::sin_permiso(),
        ErrorUsuarios::Almacen(a) => a.into(),
    }
}
