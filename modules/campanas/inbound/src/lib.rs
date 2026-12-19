//! Adaptador HTTP de campañas (spec 024, B1): lee el pedido, llama a un caso de uso y arma la respuesta (ARCH-02). Las rutas con
//! sesión cuelgan de una empresa (`/v1/empresas/{e}/campanas/…`); la pública (`/l/{codigo}/`) sirve la página aprobada sin sesión
//! y responde el mismo 404 en todo fallo. `apps/api` monta cada grupo dentro o fuera de `exigir_sesion`.

mod comandos;
mod consultas;
mod dto;
mod error;
mod publicas;
pub use publicas::{entregar, permiso_activos};
mod subida;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post};
use campanas_application::{ComandosCampanas, ConsultasCampanas, ControlDeLanding, MAX_ZIP, PaginasPublicas};
use std::sync::Arc;

/// Las rutas con sesión de campañas.
pub fn rutas<C: ComandosCampanas + 'static, Q: ConsultasCampanas + 'static, T: ControlDeLanding + 'static>(
    comandos: Arc<C>,
    consultas: Arc<Q>,
    control: Arc<T>,
) -> Router {
    let estado = (comandos, Arc::clone(&consultas));
    let escritura = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/cuestionario/copiar",
            post(comandos::copiar_cuestionario::<C, Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas",
            post(comandos::crear::<C, Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}",
            axum::routing::patch(comandos::editar::<C, Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/landing",
            axum::routing::put(comandos::guardar_landing::<C, Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/prueba",
            post(comandos::prueba::<C, Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/comprobaciones/{clave}",
            post(comandos::comprobar::<C, Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/publicar",
            post(comandos::publicar::<C, Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/terminar",
            post(comandos::terminar::<C, Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/landing/pagina",
            post(comandos::subir_pagina::<C, Q>).layer(DefaultBodyLimit::max(MAX_ZIP + 64 * 1024)),
        )
        .route("/v1/empresas/{empresa_id}/campanas/{campana_id}/landing/revision/hallazgos/{hallazgo_id}/descartar",post(comandos::descartar::<C,Q>))
        .with_state(estado);
    let controles = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/pasos/{paso}",
            post(comandos::completar_paso::<T, Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/landing/revision",
            post(comandos::revisar::<T, Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/landing/aprobar",
            post(comandos::aprobar::<T, Q>),
        )
        .with_state((control, Arc::clone(&consultas)));
    let lectura = Router::new()
        .route("/v1/empresas/{empresa_id}/campanas", get(consultas::listar::<Q>))
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}",
            get(consultas::ficha::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/pasos",
            get(consultas::pasos::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/landing/revision",
            get(consultas::revision::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/campanas/{campana_id}/landing/html-final",
            get(consultas::html_final::<Q>),
        )
        .with_state(consultas);
    escritura.merge(controles).merge(lectura)
}

/// Las rutas públicas de la landing, sin sesión: `GET /l/{codigo}/` (y `/l/{codigo}` e `index.html`) con la página aprobada.
pub fn rutas_publicas<P: PaginasPublicas + 'static>(publico: Arc<P>) -> Router {
    Router::new()
        .route("/l/{codigo}", get(publicas::pagina::<P>))
        .route("/l/{codigo}/", get(publicas::pagina::<P>))
        .route("/l/{codigo}/medicion.js", get(publicas::medicion::<P>))
        .route(
            "/l/{codigo}/{*resto}",
            get(publicas::con_resto::<P>).fallback(|| async { publicas::no_existe() }),
        )
        .with_state(publico)
}

mod pixel;
pub use pixel::rutas_pixel;

mod disenos;
pub use disenos::rutas_disenos;
