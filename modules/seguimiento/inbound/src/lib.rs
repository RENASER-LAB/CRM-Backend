//! Adaptador HTTP de seguimiento: lee el pedido, llama a un caso de uso y arma la respuesta (ARCH-02). Todas las rutas cuelgan de
//! una empresa (`/v1/empresas/{empresa_id}/seguimiento/…`). Los `POST` y `PATCH` están en `comandos` y los `GET` en `consultas`.

mod comandos;
mod consultas;
mod dto;
mod error;

use axum::Router;
use axum::routing::{get, patch, post};
use seguimiento_application::{ComandosSeguimiento, ConsultasSeguimiento};
use std::sync::Arc;

/// Las rutas de seguimiento de una empresa: los comandos y las consultas que les pasa `apps/api`. Cada lado tiene su propio
/// estado y las rutas de los dos se juntan.
pub fn rutas<C, Q>(comandos: Arc<C>, consultas: Arc<Q>) -> Router
where
    C: ComandosSeguimiento + 'static,
    Q: ConsultasSeguimiento + 'static,
{
    let de_comandos = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/seguimiento/oportunidades",
            post(comandos::crear::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/seguimiento/oportunidades/{oportunidad_id}/etapa",
            patch(comandos::mover_de_etapa::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/seguimiento/oportunidades/{oportunidad_id}/asesor",
            patch(comandos::cambiar_asesor::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/seguimiento/tareas/{tarea_id}/hecha",
            post(comandos::marcar_tarea_hecha::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/seguimiento/interacciones",
            post(comandos::registrar_interaccion::<C>),
        )
        .with_state(comandos);
    let de_consultas = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/seguimiento/leads",
            get(consultas::bandeja::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/seguimiento/kanban",
            get(consultas::kanban::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/seguimiento/oportunidades/{oportunidad_id}",
            get(consultas::ficha::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/seguimiento/tareas-hoy",
            get(consultas::tareas_de_hoy::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/seguimiento/resumen",
            get(consultas::resumen::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/seguimiento/rendimiento",
            get(consultas::rendimiento::<Q>),
        )
        .with_state(consultas);
    de_comandos.merge(de_consultas)
}
