//! Adaptador HTTP de chats: lee el pedido, llama a un caso de uso y arma la respuesta (ARCH-02). Todas las rutas son del equipo:
//! cuelgan de una empresa (`/v1/empresas/{empresa_id}/…`) y exigen la sesión de una persona. Los `POST` están en `comandos` y
//! `administracion`, los `GET` en `consultas`.

mod administracion;
mod comandos;
mod consultas;
mod dto;
mod error;

use axum::Router;
use axum::routing::{get, patch, post};
use conversaciones_application::{AdministrarChats, ComandosChats, ConsultasChats};
use std::sync::Arc;

/// Las rutas del equipo: los comandos y las consultas que les pasa `apps/api`. Cada lado tiene su propio estado y las rutas de
/// los dos se juntan. Cada ruta va escrita completa, sin `format!`: así la prueba de contrato
/// (`apps/api/tests/contrato.rs`) la lee del código y la compara con `docs/api/openapi.json`.
pub fn rutas<C, Q, A>(comandos: Arc<C>, consultas: Arc<Q>, administracion: Arc<A>) -> Router
where
    C: ComandosChats + 'static,
    Q: ConsultasChats + 'static,
    A: AdministrarChats + 'static,
{
    let de_comandos = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/conversaciones/{conversacion_id}/tomar",
            post(comandos::tomar::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/conversaciones/{conversacion_id}/mensajes",
            post(comandos::responder::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/conversaciones/{conversacion_id}/pasar",
            post(comandos::pasar::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/conversaciones/{conversacion_id}/resolver",
            post(comandos::resolver::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/conversaciones/{conversacion_id}/notas",
            post(comandos::anotar::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/conversaciones/{conversacion_id}/leido",
            post(comandos::marcar_leido::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/mensajes/{mensaje_id}/reenviar",
            post(comandos::reenviar::<C>),
        )
        .with_state(comandos);
    let de_consultas = Router::new()
        .route("/v1/empresas/{empresa_id}/lineas", get(consultas::lineas::<Q>))
        .route("/v1/empresas/{empresa_id}/canales", get(consultas::canales::<Q>))
        .route(
            "/v1/empresas/{empresa_id}/asesores",
            get(consultas::asesores::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/conversaciones",
            get(consultas::listar::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/conversaciones/{conversacion_id}",
            get(consultas::ver::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/respuestas-rapidas",
            get(consultas::respuestas_rapidas::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/plantillas",
            get(consultas::plantillas::<Q>),
        )
        .with_state(consultas);
    let de_administracion = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/lineas",
            post(administracion::crear_linea::<A>),
        )
        .route(
            "/v1/empresas/{empresa_id}/lineas/{linea_id}",
            patch(administracion::editar_linea::<A>),
        )
        .route(
            "/v1/empresas/{empresa_id}/canales",
            post(administracion::crear_canal::<A>),
        )
        .route(
            "/v1/empresas/{empresa_id}/canales/{canal_id}",
            patch(administracion::editar_canal::<A>),
        )
        .route(
            "/v1/empresas/{empresa_id}/plantillas",
            post(administracion::crear_plantilla::<A>),
        )
        .route(
            "/v1/empresas/{empresa_id}/plantillas/{plantilla_id}",
            patch(administracion::editar_plantilla::<A>),
        )
        .route(
            "/v1/empresas/{empresa_id}/respuestas-rapidas",
            post(administracion::crear_respuesta::<A>),
        )
        .route(
            "/v1/empresas/{empresa_id}/respuestas-rapidas/{respuesta_id}",
            patch(administracion::editar_respuesta::<A>),
        )
        .with_state(administracion);
    de_comandos.merge(de_consultas).merge(de_administracion)
}
