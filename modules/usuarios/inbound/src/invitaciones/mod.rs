//! Adaptador HTTP de las invitaciones (spec 013, pieza B): lee el pedido, llama a un caso de uso y arma la respuesta (ARCH-02).
//! Las rutas de gestión cuelgan de una empresa (`/v1/empresas/{empresa_id}/invitaciones…`); aceptar es `/v1/invitaciones/aceptar`,
//! sin empresa: quien acepta todavía no es de ninguna. Los `POST` están en `comandos` y el `GET` en `consultas`.

mod comandos;
mod consultas;
mod dto;
mod error;

use axum::Router;
use axum::routing::{get, post};
use std::sync::Arc;
use usuarios_application::{ComandosInvitaciones, ConsultasInvitaciones};

/// Las rutas de invitaciones: los comandos y las consultas que les pasa `apps/api`. Cada lado tiene su propio estado y las
/// rutas de los dos se juntan; `…/invitaciones` recibe un método de cada lado.
pub fn rutas_invitaciones<C, Q>(comandos: Arc<C>, consultas: Arc<Q>) -> Router
where
    C: ComandosInvitaciones + 'static,
    Q: ConsultasInvitaciones + 'static,
{
    let de_comandos = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/invitaciones",
            post(comandos::invitar::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/invitaciones/{invitacion_id}/reenviar",
            post(comandos::reenviar::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/invitaciones/{invitacion_id}/anular",
            post(comandos::anular::<C>),
        )
        .route("/v1/invitaciones/aceptar", post(comandos::aceptar::<C>))
        .with_state(comandos);
    let de_consultas = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/invitaciones",
            get(consultas::pendientes::<Q>),
        )
        .with_state(consultas);
    de_comandos.merge(de_consultas)
}
