//! Rutas de generación protegidas por la sesión del CRM.
mod editor;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Query, State},
    http::{StatusCode, header},
    response::IntoResponse,
    routing::{get, post},
};
use generador_application::{Accion, Archivo, Destino, Error, Puertos, Seleccion, Servicio, Trabajo};
use kernel::EmpresaId;
use plataforma::http::{ActorActual, ErrorHttp, JsonValido, RutaValida};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use uuid::Uuid;

/// La sesión se valida incluso si la generación está deshabilitada.
pub fn rutas<P: Puertos + 'static>(servicio: Arc<Servicio<P>>, habilitado: bool) -> Router {
    let rutas = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/cuestionarios/proponer",
            post(editor::proponer::<P>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/fotos-ia",
            post(editor::pedir_fotos::<P>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/fotos-ia/{archivo_id}/aprobar",
            post(editor::aprobar::<P>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/ajustes",
            get(editor::leer::<P>).put(editor::guardar::<P>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/generaciones",
            post(pedir::<P>).get(recuperar::<P>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/generaciones/{trabajo_id}",
            get(ver::<P>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/generaciones/{trabajo_id}/cancelar",
            post(cancelar::<P>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/generaciones/{trabajo_id}/reintentar",
            post(reintentar::<P>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/generaciones/{trabajo_id}/cambios",
            post(cambios::<P>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/landing/descargar",
            get(descargar::<P>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/landing/vista-previa",
            get(vista::<P>),
        )
        .layer(DefaultBodyLimit::max(64 * 1024))
        .with_state(servicio);
    if habilitado {
        rutas
    } else {
        rutas.route_layer(axum::middleware::from_fn(apagado))
    }
}

/// Si el ensayo está apagado no se admiten solicitudes que quedarían sin trabajador.
async fn apagado(_: axum::extract::Request, _: axum::middleware::Next) -> ErrorHttp {
    ErrorHttp::no_disponible()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pedido {
    clave: Uuid,
    ponentes: Vec<Uuid>,
    #[serde(default)]
    fotos: Vec<Uuid>,
    #[serde(default)]
    videos: Vec<Uuid>,
    #[serde(default)]
    referencias: Vec<generador_application::Referencia>,
    #[serde(default)]
    indicaciones: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cambio {
    clave: Uuid,
    indicaciones: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reintento {
    clave: Uuid,
}

#[derive(Serialize)]
struct Ficha {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    archivos: Vec<Uuid>,
    id: Uuid,
    campana_id: Uuid,
    estado: String,
    etapa: String,
    avisos: Vec<String>,
    motivo: Option<String>,
}

/// El cliente no recibe el contenido de la selección ni la reserva.
fn ficha(t: Trabajo) -> Json<Ficha> {
    Json(Ficha {
        archivos: t.informe.archivos,
        id: t.id,
        campana_id: t.destino.campana,
        estado: t.estado,
        etapa: t.informe.etapa,
        avisos: t.informe.avisos,
        motivo: t.informe.motivo,
    })
}

/// Mantiene los códigos de error de la ficha de campaña.
fn traducir(e: Error) -> ErrorHttp {
    match e {
        Error::NoExiste => ErrorHttp::no_existe("No existe la campaña, la generación o el archivo."),
        Error::SinPermiso => ErrorHttp::sin_permiso(),
        Error::Dato(campo, m) => ErrorHttp::dato_invalido(campo, m),
        Error::SinCupo(_) => ErrorHttp::conflicto("espera_cupo", "El trabajo está esperando cupo."),
        Error::Conflicto => {
            ErrorHttp::conflicto("estado_generacion", "El estado actual no permite esta operación.")
        }
        Error::Almacen(e) => ErrorHttp::from(e),
    }
}

/// La ruta fija el destino, nunca el cuerpo.
fn destino(e: Uuid, c: Uuid) -> Destino {
    Destino {
        empresa: EmpresaId::desde(e),
        campana: c,
    }
}

/// Encola una primera propuesta.
async fn pedir<P: Puertos>(
    State(s): State<Arc<Servicio<P>>>,
    ActorActual(a): ActorActual,
    RutaValida((e, c)): RutaValida<(Uuid, Uuid)>,
    JsonValido(p): JsonValido<Pedido>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let accion = Accion::Generar(Seleccion {
        origen: None,
        cantidad_fotos_ia: None,
        ponentes: p.ponentes,
        fotos: p.fotos,
        videos: p.videos,
        referencias: p.referencias,
        indicaciones: p.indicaciones,
    });
    let t = s
        .pedir(&a, destino(e, c), p.clave, accion)
        .await
        .map_err(traducir)?;
    Ok((StatusCode::ACCEPTED, ficha(t)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Recuperar {
    clave: Uuid,
    #[serde(default)]
    imagen: bool,
}

/// Recupera la respuesta de la solicitud sin volver a enviar indicaciones ni datos de ponentes.
async fn recuperar<P: Puertos>(
    State(s): State<Arc<Servicio<P>>>,
    ActorActual(a): ActorActual,
    RutaValida((e, c)): RutaValida<(Uuid, Uuid)>,
    Query(p): Query<Recuperar>,
) -> Result<impl IntoResponse, ErrorHttp> {
    Ok(ficha(
        s.recuperar(&a, destino(e, c), p.clave, p.imagen)
            .await
            .map_err(traducir)?,
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Propuesta {
    archivo: Option<Uuid>,
}

/// Devuelve la ficha o una sola imagen de prueba del trabajo autorizado.
async fn ver<P: Puertos>(
    State(s): State<Arc<Servicio<P>>>,
    ActorActual(a): ActorActual,
    RutaValida((e, c, id)): RutaValida<(Uuid, Uuid, Uuid)>,
    Query(q): Query<Propuesta>,
) -> Result<impl IntoResponse, ErrorHttp> {
    if let Some(archivo) = q.archivo {
        let bytes = s
            .vista_foto(&a, destino(e, c), id, archivo)
            .await
            .map_err(traducir)?;
        return Ok((
            [
                (header::CONTENT_TYPE, "image/png"),
                (header::CACHE_CONTROL, "private, no-store"),
            ],
            bytes,
        )
            .into_response());
    }
    Ok(ficha(s.ver(&a, destino(e, c), id).await.map_err(traducir)?).into_response())
}

/// Devuelve la ficha después de la cancelación.
async fn cancelar<P: Puertos>(
    State(s): State<Arc<Servicio<P>>>,
    ActorActual(a): ActorActual,
    RutaValida((e, c, id)): RutaValida<(Uuid, Uuid, Uuid)>,
) -> Result<impl IntoResponse, ErrorHttp> {
    Ok(ficha(s.cancelar(&a, destino(e, c), id).await.map_err(traducir)?))
}

/// Reintenta con una clave nueva y los ponentes originales.
async fn reintentar<P: Puertos>(
    State(s): State<Arc<Servicio<P>>>,
    ActorActual(a): ActorActual,
    RutaValida((e, c, id)): RutaValida<(Uuid, Uuid, Uuid)>,
    JsonValido(p): JsonValido<Reintento>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let t = s
        .pedir(&a, destino(e, c), p.clave, Accion::Reintentar(id))
        .await
        .map_err(traducir)?;
    Ok((StatusCode::ACCEPTED, ficha(t)))
}

/// Solicita una variante de una propuesta terminada.
async fn cambios<P: Puertos>(
    State(s): State<Arc<Servicio<P>>>,
    ActorActual(a): ActorActual,
    RutaValida((e, c, id)): RutaValida<(Uuid, Uuid, Uuid)>,
    JsonValido(p): JsonValido<Cambio>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let t = s
        .pedir(&a, destino(e, c), p.clave, Accion::Cambios(id, p.indicaciones))
        .await
        .map_err(traducir)?;
    Ok((StatusCode::ACCEPTED, ficha(t)))
}

/// Solo el equipo con sesión puede descargar el paquete.
async fn descargar<P: Puertos>(
    State(s): State<Arc<Servicio<P>>>,
    ActorActual(a): ActorActual,
    RutaValida((e, c)): RutaValida<(Uuid, Uuid)>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let bytes = s
        .descargar(&a, destino(e, c), Archivo::Zip)
        .await
        .map_err(traducir)?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/zip"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"landing.zip\"",
            ),
            (header::CACHE_CONTROL, "private, no-store"),
        ],
        bytes,
    ))
}

#[derive(Deserialize)]
struct Vista {
    pagina: Option<String>,
}

/// El borrador se puede inspeccionar sin ejecutar guiones ni enviar un formulario.
async fn vista<P: Puertos>(
    State(s): State<Arc<Servicio<P>>>,
    ActorActual(a): ActorActual,
    RutaValida((e, c)): RutaValida<(Uuid, Uuid)>,
    Query(q): Query<Vista>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let archivo = match q.pagina.as_deref() {
        None | Some("landing") => Archivo::Portada,
        Some("gracias") => Archivo::Gracias,
        _ => return Err(ErrorHttp::dato_invalido("pagina", "Elige landing o gracias.")),
    };
    let bytes = s.descargar(&a, destino(e, c), archivo).await.map_err(traducir)?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "private, no-store"),
            (
                header::CONTENT_SECURITY_POLICY,
                "sandbox; default-src 'none'; img-src data:; font-src data:; style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'",
            ),
        ],
        bytes,
    ))
}
