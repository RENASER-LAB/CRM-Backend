//! Adaptador HTTP de chats: lee el pedido, llama a un caso de uso y arma la respuesta (ARCH-02). Dos grupos de rutas:
//! las del equipo, que cuelgan de una empresa (`/v1/empresas/{empresa_id}/…`) y exigen la sesión de una persona, y las del bot
//! externo (`/v1/bot/empresas/{empresa_id}/…`), que exigen su cuenta de servicio. Los `POST` están en `comandos` y `bot`, los
//! `GET` en `consultas`.

mod administracion;
mod bot;
mod comandos;
mod consultas;
mod dto;
mod error;

use axum::Router;
use axum::routing::{get, patch, post};
use conversaciones_application::{AdministrarChats, ComandosBot, ComandosChats, ConsultasChats};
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
            "/v1/empresas/{empresa_id}/conversaciones/{conversacion_id}/devolver-al-bot",
            post(comandos::devolver_al_bot::<C>),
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

/// Las rutas del bot externo. `apps/api` las protege con el middleware de la cuenta de servicio, no con el de las personas.
/// Van escritas completas, como las del equipo, para que la prueba de contrato las lea.
pub fn rutas_bot<B: ComandosBot + 'static>(bot: Arc<B>) -> Router {
    Router::new()
        .route(
            "/v1/bot/empresas/{empresa_id}/mensajes-entrantes",
            post(bot::recibir::<B>),
        )
        .route(
            "/v1/bot/empresas/{empresa_id}/conversaciones/{conversacion_id}/mensajes-del-bot",
            post(bot::mensaje_del_bot::<B>),
        )
        .route(
            "/v1/bot/empresas/{empresa_id}/conversaciones/{conversacion_id}/pase",
            post(bot::pedir_pase::<B>),
        )
        .route(
            "/v1/bot/empresas/{empresa_id}/conversaciones/{conversacion_id}/calificacion",
            post(bot::calificar::<B>),
        )
        .route(
            "/v1/bot/empresas/{empresa_id}/cola-salida/arrendar",
            post(bot::arrendar::<B>),
        )
        .route(
            "/v1/bot/empresas/{empresa_id}/cola-salida/{mensaje_id}/confirmacion",
            post(bot::confirmar::<B>),
        )
        .with_state(bot)
}
