//! Adaptador HTTP de empresas: lee el pedido, llama a un caso de uso y arma la respuesta (ARCH-02). No toca la base
//! ni el dominio: solo los puertos de entrada de `empresas-application`. Los `POST` y `PATCH` están en `comandos` y
//! los `GET` en `consultas`. Las rutas de las marcas de una empresa están en `marcas` ([`rutas_marcas`]).

mod comandos;
mod consultas;
mod dto;
mod error;
mod marcas;

use axum::Router;
use axum::routing::{get, patch, post};
use empresas_application::{ComandosEmpresas, ConsultasEmpresas};
use std::sync::Arc;

pub use marcas::rutas as rutas_marcas;

/// Las rutas de empresas bajo `/v1/empresas`: los comandos y las consultas que les pasa `apps/api`. Cada lado tiene su
/// propio estado y las rutas de los dos se juntan; `/v1/empresas` y `/v1/empresas/{id}` reciben un método de cada lado.
pub fn rutas<C, Q>(comandos: Arc<C>, consultas: Arc<Q>) -> Router
where
    C: ComandosEmpresas + 'static,
    Q: ConsultasEmpresas + 'static,
{
    let de_comandos = Router::new()
        .route("/v1/empresas", post(comandos::crear::<C>))
        .route("/v1/empresas/{id}", patch(comandos::editar::<C>))
        .route("/v1/empresas/{id}/suspender", post(comandos::suspender::<C>))
        .route("/v1/empresas/{id}/activar", post(comandos::activar::<C>))
        .with_state(comandos);
    let de_consultas = Router::new()
        .route("/v1/empresas", get(consultas::listar::<Q>))
        .route("/v1/empresas/{id}", get(consultas::ver::<Q>))
        .with_state(consultas);
    de_comandos.merge(de_consultas)
}
