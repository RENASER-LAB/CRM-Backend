//! Adaptador HTTP de contactos: lee el pedido, llama a un caso de uso y arma la respuesta (ARCH-02). Las rutas cuelgan de
//! una empresa (`/v1/empresas/{empresa_id}/contactos…`). Los `POST` y `PATCH` están en `comandos` y los `GET` en
//! `consultas`.

mod comandos;
mod consultas;
mod dto;
mod error;

use axum::Router;
use axum::routing::{delete, get, post};
use contactos_application::{ComandosContactos, ConsultasContactos};
use kernel::{ContactoId, EmpresaId};
use std::sync::Arc;
use uuid::Uuid;

/// Las rutas de contactos de una empresa: los comandos y las consultas que les pasa `apps/api`. Cada lado tiene su propio
/// estado y las rutas de los dos se juntan; `…/contactos` y `…/contactos/{contacto_id}` reciben un método de cada lado.
pub fn rutas<C, Q>(comandos: Arc<C>, consultas: Arc<Q>) -> Router
where
    C: ComandosContactos + 'static,
    Q: ConsultasContactos + 'static,
{
    let de_comandos = Router::new()
        .route("/v1/empresas/{empresa_id}/contactos", post(comandos::crear::<C>))
        .route(
            "/v1/empresas/{empresa_id}/contactos/{contacto_id}",
            axum::routing::patch(comandos::editar::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/contactos/{contacto_id}/identidades",
            post(comandos::agregar_identidad::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/contactos/{contacto_id}/identidades/{identidad_id}",
            delete(comandos::quitar_identidad::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/contactos/{contacto_id}/consentimiento",
            post(comandos::registrar_consentimiento::<C>),
        )
        .with_state(comandos);
    let de_consultas = Router::new()
        .route("/v1/empresas/{empresa_id}/contactos", get(consultas::listar::<Q>))
        .route(
            "/v1/empresas/{empresa_id}/contactos/{contacto_id}",
            get(consultas::ver::<Q>),
        )
        .with_state(consultas);
    de_comandos.merge(de_consultas)
}

/// Ids de una ruta con empresa y contacto. Los usan los handlers de los dos lados.
pub(crate) fn ids((empresa, contacto): (Uuid, Uuid)) -> (EmpresaId, ContactoId) {
    (EmpresaId::desde(empresa), ContactoId::desde(contacto))
}
