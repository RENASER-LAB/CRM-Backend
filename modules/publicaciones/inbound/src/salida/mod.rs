//! Las rutas de aprobar y publicar (spec 023) bajo `/v1/empresas/{empresa_id}/publicaciones/…`: los comandos en `comandos`, las
//! consultas en `consultas`, lo que entra y sale en `dto` y la traducción de errores en `error`. Los segmentos fijos
//! (`aprobacion`, `cuentas`, `calendario`, `no-salieron`, `destinos`) no chocan con `{publicacion_id}`: un id es un UUID.

mod comandos;
mod consultas;
mod dto;
mod error;

use axum::Router;
use axum::routing::{get, post, put};
use publicaciones_application::ports::inbound::salida::{ComandosSalida, ConsultasSalida};
use std::sync::Arc;

/// Las rutas de comandos y consultas de salida, cada lado con su estado. Las rutas van escritas enteras: la prueba de contrato
/// (`apps/api/tests/contrato.rs`) las lee del código. Las monta `apps/api` detrás de la sesión.
pub fn rutas<C, Q>(comandos: Arc<C>, consultas: Arc<Q>) -> Router
where
    C: ComandosSalida + 'static,
    Q: ConsultasSalida + 'static,
{
    let de_comandos = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/publicaciones/{publicacion_id}/destinos",
            put(comandos::fijar_destinos::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/publicaciones/{publicacion_id}/aprobar",
            post(comandos::aprobar::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/publicaciones/{publicacion_id}/devolver",
            post(comandos::devolver::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/publicaciones/{publicacion_id}/salida-directa",
            post(comandos::salida_directa::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/publicaciones/{publicacion_id}/destinos/{destino_id}/reintentar",
            post(comandos::reintentar::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/publicaciones/{publicacion_id}/destinos/{destino_id}/cancelar",
            post(comandos::cancelar::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/publicaciones/aprobacion/formatos/{formato}",
            put(comandos::fijar_formato::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/publicaciones/aprobacion/revisar-todo",
            put(comandos::fijar_revisar_todo::<C>),
        )
        .with_state(comandos);
    let de_consultas = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/publicaciones/cuentas",
            get(consultas::cuentas::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/publicaciones/{publicacion_id}/salida",
            get(consultas::salida::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/publicaciones/calendario",
            get(consultas::calendario::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/publicaciones/no-salieron",
            get(consultas::no_salieron::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/publicaciones/aprobacion/reglas",
            get(consultas::reglas::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/publicaciones/destinos/{destino_id}/metricas",
            get(consultas::metricas::<Q>),
        )
        .with_state(consultas);
    de_comandos.merge(de_consultas)
}
