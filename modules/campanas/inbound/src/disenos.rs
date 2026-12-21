//! El estudio consulta la colección por campaña. Solo las descargas aceptan un formato.
use crate::error::a_http;
use axum::{
    Json, Router,
    extract::State,
    http::{StatusCode, header},
    response::IntoResponse,
    routing::{get, post},
};
use campanas_application::disenos::{
    AccionDiseno, CambiarDisenos, ConsultarDisenos, EdicionVista, FormatoDiseno,
};
use kernel::{CampanaId, EmpresaId};
use plataforma::http::{ActorActual, ConsultaValida, ErrorHttp, JsonValido, RutaValida};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use time::OffsetDateTime;
use uuid::Uuid;

/// Comparte el servicio de comandos de la campaña y la lectura del historial.
pub fn rutas_disenos<C: CambiarDisenos + 'static, Q: ConsultarDisenos + 'static>(c: Arc<C>, q: Q) -> Router {
    Router::new()
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/landing/disenos",
            get(listar::<C, Q>).post(guardar::<C, Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/landing/disenos/{diseno_id}/usar",
            post(usar::<C, Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/landing/disenos/{diseno_id}/descargar",
            get(descargar::<C, Q>),
        )
        .with_state((c, Arc::new(q)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Guardar {
    nombre: String,
    version: i32,
    edicion_id: Uuid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Elegir {
    version: i32,
    edicion_id: Option<Uuid>,
}

#[derive(Serialize)]
struct Resumen {
    id: Uuid,
    nombre: String,
    origen: String,
    formato: String,
    #[serde(with = "time::serde::rfc3339")]
    creado_en: OffsetDateTime,
    en_edicion: bool,
    publicado: bool,
}

#[derive(Serialize)]
struct Lista {
    campana_id: Uuid,
    version: i32,
    edicion_id: Option<Uuid>,
    datos: Vec<Resumen>,
}

type Estado<C, Q> = (Arc<C>, Arc<Q>);

/// La colección entrega las referencias observadas que ambas escrituras comprobarán.
async fn listar<C: CambiarDisenos, Q: ConsultarDisenos>(
    State((_, q)): State<Estado<C, Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((e, c)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<Lista>, ErrorHttp> {
    let resultado = q
        .listar(&actor, EmpresaId::desde(e), CampanaId::desde(c))
        .await
        .map_err(a_http)?;
    let datos = resultado
        .datos
        .into_iter()
        .map(|d| Resumen {
            id: d.id,
            nombre: d.nombre,
            origen: d.origen,
            formato: d.formato,
            creado_en: d.creado_en,
            en_edicion: d.en_edicion,
            publicado: d.publicado,
        })
        .collect();
    Ok(Json(Lista {
        campana_id: c,
        version: resultado.edicion.version,
        edicion_id: resultado.edicion.archivo,
        datos,
    }))
}

/// Guarda exactamente el archivo que el usuario vio en la edición.
async fn guardar<C: CambiarDisenos, Q: ConsultarDisenos>(
    State((s, _)): State<Estado<C, Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((e, c)): RutaValida<(Uuid, Uuid)>,
    JsonValido(p): JsonValido<Guardar>,
) -> Result<StatusCode, ErrorHttp> {
    let visto = EdicionVista {
        version: p.version,
        archivo: Some(p.edicion_id),
    };
    s.cambiar_diseno(
        &actor,
        EmpresaId::desde(e),
        CampanaId::desde(c),
        visto,
        AccionDiseno::Guardar(p.nombre),
    )
    .await
    .map_err(a_http)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Recupera por identificador de diseño, sin aceptar como destino un archivo enviado por el cliente.
async fn usar<C: CambiarDisenos, Q: ConsultarDisenos>(
    State((s, _)): State<Estado<C, Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((e, c, d)): RutaValida<(Uuid, Uuid, Uuid)>,
    JsonValido(p): JsonValido<Elegir>,
) -> Result<StatusCode, ErrorHttp> {
    let visto = EdicionVista {
        version: p.version,
        archivo: p.edicion_id,
    };
    s.cambiar_diseno(
        &actor,
        EmpresaId::desde(e),
        CampanaId::desde(c),
        visto,
        AccionDiseno::Usar(d),
    )
    .await
    .map_err(a_http)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Descarga {
    formato: String,
}

/// El navegador no puede enviar formularios ni contactar otros orígenes al abrir el HTML.
async fn descargar<C: CambiarDisenos, Q: ConsultarDisenos>(
    State((_, q)): State<Estado<C, Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((e, c, d)): RutaValida<(Uuid, Uuid, Uuid)>,
    ConsultaValida(p): ConsultaValida<Descarga>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let (formato, tipo, disposicion) = match p.formato.as_str() {
        "zip" => (
            FormatoDiseno::Zip,
            "application/zip",
            "attachment; filename=\"landing.zip\"",
        ),
        "vista" => (FormatoDiseno::Vista, "text/html; charset=utf-8", "inline"),
        "html" => (
            FormatoDiseno::Html,
            "text/html; charset=utf-8",
            "attachment; filename=\"landing.html\"",
        ),
        _ => return Err(ErrorHttp::dato_invalido("formato", "Elige vista, html o zip.")),
    };
    let bytes = q
        .descargar(&actor, EmpresaId::desde(e), CampanaId::desde(c), d, formato)
        .await
        .map_err(a_http)?;
    Ok((
        [
            (header::CONTENT_TYPE, tipo),
            (header::CONTENT_DISPOSITION, disposicion),
            (header::CACHE_CONTROL, "private, no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (
                header::CONTENT_SECURITY_POLICY,
                "sandbox; default-src 'none'; img-src data:; font-src data:; style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'",
            ),
        ],
        bytes,
    ))
}
