//! Adaptador HTTP de publicaciones: lee el pedido, llama a un caso de uso y arma la respuesta (ARCH-02). No toca la base ni
//! el dominio: solo los puertos de entrada de `publicaciones-application`. El `POST` está en `comandos`, los `GET` en
//! `consultas` (publicaciones y cómo va un pedido), lo que entra y sale en `dto` y la traducción de errores en `error`. El trabajador que produce las
//! publicaciones no vive aquí: lo lanza `apps/api`.

mod comandos;
mod consultas;
mod dto;
mod error;
mod salida;

use axum::Router;
use axum::routing::{get, post};
use publicaciones_application::ports::inbound::{
    ConsultaImagen, ConsultasPedidos, ConsultasPublicaciones, PedirPublicaciones,
};
use std::sync::Arc;

pub use salida::rutas as rutas_de_salida;

/// Las rutas de publicaciones bajo `/v1/empresas/{empresa_id}/publicaciones`, con el caso de uso de pedir, las consultas de
/// publicaciones, las de pedidos y la de imágenes que les pasa `apps/api`. Cada lado tiene su propio estado y las rutas se juntan. Las monta
/// `apps/api` detrás de la sesión, junto con las de empresas y usuarios.
pub fn rutas<P, Q, T, I>(pedir: Arc<P>, consultas: Arc<Q>, pedidos: Arc<T>, imagenes: Arc<I>) -> Router
where
    P: PedirPublicaciones + 'static,
    Q: ConsultasPublicaciones + 'static,
    T: ConsultasPedidos + 'static,
    I: ConsultaImagen + 'static,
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
    let de_pedidos = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/publicaciones/pedidos/{trabajo_id}",
            get(consultas::ver_pedido::<T>),
        )
        .with_state(pedidos);
    let de_imagenes = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/publicaciones/{publicacion_id}/laminas/{orden}/imagen",
            get(consultas::imagen::<I>),
        )
        .with_state(imagenes);
    de_comandos
        .merge(de_consultas)
        .merge(de_pedidos)
        .merge(de_imagenes)
}
