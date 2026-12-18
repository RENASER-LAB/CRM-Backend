//! Adaptador HTTP de anuncios (spec 024, B1): lee el pedido, llama a un caso de uso y arma la respuesta (ARCH-02). Las cuentas
//! que anuncian (`/anuncios/cuentas`) y la biblioteca de una marca (`/marcas/{m}/recursos`), siempre bajo una empresa.

mod comandos;
mod consultas;
mod dto;
mod error;

use anuncios_application::{ComandosAnuncios, ConsultasAnuncios};
use axum::Router;
use axum::routing::{get, patch};
use std::sync::Arc;

/// Las rutas de anuncios. `apps/api` les pone la sesión.
pub fn rutas<C: ComandosAnuncios + 'static, Q: ConsultasAnuncios + 'static>(
    comandos: Arc<C>,
    consultas: Arc<Q>,
) -> Router {
    let escritura = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/anuncios/cuentas",
            axum::routing::post(comandos::crear_cuenta::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/anuncios/cuentas/{cuenta_id}",
            patch(comandos::cambiar_cuenta::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/marcas/{marca_id}/recursos",
            axum::routing::post(comandos::crear_recurso::<C>),
        )
        .with_state(comandos);
    let lectura = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/anuncios/cuentas",
            get(consultas::cuentas::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/marcas/{marca_id}/recursos",
            get(consultas::recursos::<Q>),
        )
        .with_state(consultas);
    escritura.merge(lectura)
}

mod pixel;
pub use pixel::rutas_pixel;
