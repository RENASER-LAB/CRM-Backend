//! Adaptador HTTP de publicaciones: lee el pedido, llama a un caso de uso y arma la respuesta (ARCH-02). No toca la base ni
//! el dominio: solo los puertos de entrada de `publicaciones-application`. El `POST` está en `comandos`, los `GET` en
//! `consultas`, lo que entra y sale en `dto` y la traducción de errores en `error`. El trabajador que produce las
//! publicaciones no vive aquí: lo lanza `apps/api`.

mod comandos;
mod consultas;
mod dto;
mod error;

use axum::Router;
use axum::routing::{get, post};
use publicaciones_application::ports::inbound::{ConsultasPublicaciones, PedirPublicaciones};
use std::sync::Arc;

/// Las rutas de publicaciones bajo `/v1/empresas/{empresa_id}/publicaciones`, con el caso de uso de pedir y las consultas
/// que les pasa `apps/api`. Cada lado tiene su propio estado y las rutas se juntan. Las monta `apps/api` detrás de la
/// sesión, junto con las de empresas y usuarios.
pub fn rutas<P, Q>(pedir: Arc<P>, consultas: Arc<Q>) -> Router
where
    P: PedirPublicaciones + 'static,
    Q: ConsultasPublicaciones + 'static,
{
    let de_comandos = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/publicaciones/pedidos",
            post(comandos::pedir::<P>),
        )
        .with_state(pedir);
    let de_consultas = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/publicaciones",
            get(consultas::listar::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/publicaciones/{publicacion_id}",
            get(consultas::ver::<Q>),
        )
        .with_state(consultas);
    de_comandos.merge(de_consultas)
}
