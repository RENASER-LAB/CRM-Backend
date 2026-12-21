//! Handlers de las consultas de campañas: la lista, la ficha, los pasos y la revisión, con [`ConsultasCampanas`].

use crate::dto::{
    CampanaResumen, FichaRespuesta, FiltroLista, ListaRespuesta, PasosRespuesta, RevisionRespuesta, pasos_de,
};
use crate::error::a_http;
use axum::Json;
use axum::extract::State;
use campanas_application::{ConsultasCampanas, EstadoCampana, FiltroCampanas};
use kernel::{CampanaId, EmpresaId, Limite};
use plataforma::http::{ActorActual, ConsultaValida, ErrorHttp, RutaValida};
use std::sync::Arc;
use uuid::Uuid;

/// `GET …/campanas?estado&marca_id&cuenta_id&buscar&cursor&limite`.
pub(crate) async fn listar<Q: ConsultasCampanas>(
    State(q): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(f): ConsultaValida<FiltroLista>,
) -> Result<Json<ListaRespuesta>, ErrorHttp> {
    let estado = match f.estado.as_deref() {
        None => None,
        Some(t) => Some(
            EstadoCampana::desde_texto(t)
                .ok_or_else(|| ErrorHttp::dato_invalido("estado", "borrador, publicada o terminada"))?,
        ),
    };
    let pagina = q
        .listar(
            &actor,
            EmpresaId::desde(empresa),
            FiltroCampanas {
                estado,
                marca: f.marca_id.map(kernel::MarcaId::desde),
                cuenta: f.cuenta_id,
                buscar: f
                    .buscar
                    .map(|texto| texto.trim().to_owned())
                    .filter(|texto| !texto.is_empty()),
            },
            f.cursor,
            Limite::desde(f.limite),
        )
        .await
        .map_err(a_http)?;
    Ok(Json(ListaRespuesta {
        datos: pagina.datos.iter().map(CampanaResumen::de).collect(),
        siguiente: pagina.siguiente,
    }))
}

/// `GET …/campanas/{c}`.
pub(crate) async fn ficha<Q: ConsultasCampanas>(
    State(q): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, campana)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<FichaRespuesta>, ErrorHttp> {
    let f = q
        .ficha_con_atribucion(&actor, EmpresaId::desde(empresa), CampanaId::desde(campana))
        .await
        .map_err(a_http)?;
    Ok(Json((&f).into()))
}

/// `GET …/campanas/{c}/pasos`: los seis pasos calculados (404 si la campaña no tiene landing).
pub(crate) async fn pasos<Q: ConsultasCampanas>(
    State(q): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, campana)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<PasosRespuesta>, ErrorHttp> {
    let f = q
        .ficha(&actor, EmpresaId::desde(empresa), CampanaId::desde(campana))
        .await
        .map_err(a_http)?;
    pasos_de(&f)
        .map(Json)
        .ok_or_else(|| ErrorHttp::no_existe("La campaña no tiene landing."))
}

/// `GET …/landing/revision`: el estado de la revisión vigente y si está al día con la huella de hoy.
pub(crate) async fn revision<Q: ConsultasCampanas>(
    State(q): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, campana)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<RevisionRespuesta>, ErrorHttp> {
    let r = q
        .revision(&actor, EmpresaId::desde(empresa), CampanaId::desde(campana))
        .await
        .map_err(a_http)?;
    let fechas=r.fechas.into_iter().map(|(id,t)|serde_json::json!({"id":id,"inicia_en":t.format(&time::format_description::well_known::Rfc3339).ok()})).collect();
    Ok(Json(RevisionRespuesta {
        estado: r.estado,
        al_dia: r.al_dia,
        hallazgos: r.hallazgos,
        opciones: r.opciones,
        fechas,
    }))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Descarga {
    formato: Option<String>,
}

/// Fuerza descarga para impedir que el navegador interprete una subida con la sesión del equipo.
pub(crate) async fn html_final<Q: ConsultasCampanas>(
    State(q): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((e, c)): RutaValida<(Uuid, Uuid)>,
    ConsultaValida(d): ConsultaValida<Descarga>,
) -> Result<impl axum::response::IntoResponse, ErrorHttp> {
    use axum::http::header;
    let (fragmento, nombre) = match d.formato.as_deref() {
        None | Some("html") => (false, "attachment; filename=pagina.html"),
        Some("fragmento") => (true, "attachment; filename=fragmento.html"),
        _ => return Err(ErrorHttp::dato_invalido("formato", "html o fragmento")),
    };
    let bytes = q
        .html_final(&actor, EmpresaId::desde(e), CampanaId::desde(c), fragmento)
        .await
        .map_err(a_http)?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CONTENT_DISPOSITION, nombre),
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CONTENT_SECURITY_POLICY, "sandbox; default-src 'none'"),
        ],
        bytes,
    ))
}
