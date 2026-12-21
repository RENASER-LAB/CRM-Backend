//! Handlers de las consultas de Studios (`GET`): cada uno llama a [`ConsultasStudios`]. La descarga del video lleva las cabeceras
//! que impiden que el navegador lo interprete o lo guarde en una caché compartida. Los comandos están en `comandos`.

use crate::dto::FiltroDto;
use crate::error::a_http;
use crate::vistas::{PaginaDto, PaginaMaterialesDto, PerfilVistaDto, ProduccionDto};
use axum::Json;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use kernel::{EmpresaId, MarcaId};
use plataforma::http::{ActorActual, ConsultaValida, ErrorHttp, RutaValida};
use std::sync::Arc;
use studios_application::ports::inbound::{ConsultasStudios, FiltroProducciones};
use studios_application::ports::outbound::{CursorMateriales, CursorProducciones};
use uuid::Uuid;

/// El texto de un cursor mal escrito como dato inválido (422).
fn cursor_malo(motivo: String) -> ErrorHttp {
    ErrorHttp::dato_invalido("despues", motivo)
}

/// `GET …/studios/producciones`: una página con [`ConsultasStudios::listar`], de la más nueva a la más vieja.
pub(crate) async fn listar<Q: ConsultasStudios>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(f): ConsultaValida<FiltroDto>,
) -> Result<Json<PaginaDto>, ErrorHttp> {
    let despues = f
        .despues()
        .map_err(cursor_malo)?
        .map(|(creado_en, id)| CursorProducciones { creado_en, id });
    let filtro = FiltroProducciones {
        estado: f.estado(),
        despues,
        limite: f.limite(),
    };
    let pagina = consultas
        .listar(&actor, EmpresaId::desde(empresa), filtro)
        .await
        .map_err(a_http)?;
    Ok(Json(pagina.into()))
}

/// `GET …/producciones/{id}`: una producción con [`ConsultasStudios::ver`].
pub(crate) async fn ver<Q: ConsultasStudios>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, id)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<ProduccionDto>, ErrorHttp> {
    let vista = consultas
        .ver(&actor, EmpresaId::desde(empresa), id)
        .await
        .map_err(a_http)?;
    Ok(Json(vista.into()))
}

/// `GET …/producciones/{id}/video`: el MP4 con [`ConsultasStudios::video`], como descarga (`attachment`), sin que el navegador
/// adivine su tipo (`nosniff`) y sin caché compartida (`private, no-store`). El nombre solo lleva letras, números, `.`, `-` y `_`.
pub(crate) async fn video<Q: ConsultasStudios>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, id)): RutaValida<(Uuid, Uuid)>,
) -> Result<Response, ErrorHttp> {
    let v = consultas
        .video(&actor, EmpresaId::desde(empresa), id)
        .await
        .map_err(a_http)?;
    let nombre: String = v
        .nombre
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect();
    let disposicion = HeaderValue::from_str(&format!("attachment; filename=\"{nombre}\""))
        .map_err(|_| ErrorHttp::interno())?;
    let mut r = Response::new(Body::from(v.bytes));
    *r.status_mut() = StatusCode::OK;
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("video/mp4"));
    h.insert(header::CONTENT_DISPOSITION, disposicion);
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    Ok(r)
}

/// `GET …/studios/materiales`: una página con [`ConsultasStudios::materiales`].
pub(crate) async fn materiales<Q: ConsultasStudios>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(f): ConsultaValida<FiltroDto>,
) -> Result<Json<PaginaMaterialesDto>, ErrorHttp> {
    let despues = f
        .despues()
        .map_err(cursor_malo)?
        .map(|(creado_en, id)| CursorMateriales { creado_en, id });
    let pagina = consultas
        .materiales(&actor, EmpresaId::desde(empresa), despues, f.limite())
        .await
        .map_err(a_http)?;
    Ok(Json(pagina.into()))
}

/// `GET …/marcas/{marca_id}/perfil`: el perfil de una marca con [`ConsultasStudios::perfil`].
pub(crate) async fn perfil<Q: ConsultasStudios>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, marca)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<PerfilVistaDto>, ErrorHttp> {
    let vista = consultas
        .perfil(&actor, EmpresaId::desde(empresa), MarcaId::desde(marca))
        .await
        .map_err(a_http)?;
    Ok(Json(vista.into()))
}
