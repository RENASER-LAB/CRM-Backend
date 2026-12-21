//! Adaptador HTTP de Studios: lee el pedido, llama a un caso de uso y arma la respuesta (ARCH-02). No toca la base ni el
//! dominio: solo los puertos de entrada de `studios-application`. Los comandos (`POST` y `PUT`) están en `comandos`, las
//! consultas (`GET`) en `consultas` (CQRS ligero), lo que entra en `dto`, lo que sale en `vistas` y la traducción de errores en
//! `error`. El trabajador que produce los videos no vive aquí: lo lanza `apps/api`.

mod comandos;
mod consultas;
mod dto;
mod error;
mod vistas;

use axum::Router;
use axum::routing::{get, post, put};
use std::sync::Arc;
use studios_application::ports::inbound::{ComandosStudios, ConsultasStudios};

/// Las rutas de Studios bajo `/v1/empresas/{empresa_id}/studios`, con los comandos y las consultas que les pasa `apps/api`. Cada
/// lado tiene su propio estado y las rutas se juntan. Las monta `apps/api` detrás de la sesión, junto con las demás.
pub fn rutas<C, Q>(comandos: Arc<C>, consultas: Arc<Q>) -> Router
where
    C: ComandosStudios + 'static,
    Q: ConsultasStudios + 'static,
{
    let de_comandos = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/studios/producciones",
            post(comandos::pedir::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/studios/producciones/{id}/cancelar",
            post(comandos::cancelar::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/studios/producciones/{id}/aprobar",
            post(comandos::aprobar::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/studios/producciones/{id}/devolver",
            post(comandos::devolver::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/studios/materiales",
            post(comandos::registrar_material::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/studios/marcas/{marca_id}/perfil",
            put(comandos::guardar_perfil::<C>),
        )
        .with_state(comandos);
    let de_consultas = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/studios/producciones",
            get(consultas::listar::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/studios/producciones/{id}",
            get(consultas::ver::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/studios/producciones/{id}/video",
            get(consultas::video::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/studios/materiales",
            get(consultas::materiales::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/studios/marcas/{marca_id}/perfil",
            get(consultas::perfil::<Q>),
        )
        .with_state(consultas);
    de_comandos.merge(de_consultas)
}
