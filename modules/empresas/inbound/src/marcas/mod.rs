//! Rutas HTTP de las marcas de una empresa: `/v1/empresas/{empresa_id}/marcas…`. Los `POST` y `PATCH` están en
//! `comandos` y los `GET` en `consultas`; `dto` es lo que entra y sale.

mod comandos;
mod consultas;
mod dto;

use axum::Router;
use axum::routing::{get, patch, post};
use empresas_application::{ComandosMarcas, ConsultasMarcas};
use std::sync::Arc;

/// Las rutas de marcas, con los comandos y las consultas que les pasa `apps/api`. Cada lado tiene su propio estado y las
/// rutas de los dos se juntan; `…/marcas` y `…/marcas/{marca_id}` reciben un método de cada lado. Las monta `apps/api`
/// detrás de la sesión, junto con las de empresas.
pub fn rutas<C, Q>(comandos: Arc<C>, consultas: Arc<Q>) -> Router
where
    C: ComandosMarcas + 'static,
    Q: ConsultasMarcas + 'static,
{
    let de_comandos = Router::new()
        .route("/v1/empresas/{empresa_id}/marcas", post(comandos::crear::<C>))
        .route(
            "/v1/empresas/{empresa_id}/marcas/{marca_id}",
            patch(comandos::editar::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/marcas/{marca_id}/archivar",
            post(comandos::archivar::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/marcas/{marca_id}/activar",
            post(comandos::activar::<C>),
        )
        .with_state(comandos);
    let de_consultas = Router::new()
        .route("/v1/empresas/{empresa_id}/marcas", get(consultas::listar::<Q>))
        .route(
            "/v1/empresas/{empresa_id}/marcas/{marca_id}",
            get(consultas::ver::<Q>),
        )
        .with_state(consultas);
    de_comandos.merge(de_consultas)
}
