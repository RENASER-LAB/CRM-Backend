//! Adaptador HTTP de usuarios: lee el pedido, llama a un caso de uso y arma la respuesta (ARCH-02). Todas las rutas
//! cuelgan de una empresa: `/v1/empresas/{empresa_id}/…`. Los `POST` y `PATCH` están en `comandos` y los `GET` en
//! `consultas`.

mod comandos;
mod consultas;
mod dto;
mod error;

use axum::Router;
use axum::routing::{get, patch, post};
use kernel::{EmpresaId, UsuarioId};
use std::sync::Arc;
use usuarios_application::{ComandosUsuarios, ConsultasUsuarios};
use uuid::Uuid;

/// Las rutas de personas y roles de una empresa: los comandos y las consultas que les pasa `apps/api`. Cada lado tiene
/// su propio estado y las rutas de los dos se juntan; `…/usuarios` y `…/usuarios/{usuario_id}` reciben un método de
/// cada lado.
pub fn rutas<C, Q>(comandos: Arc<C>, consultas: Arc<Q>) -> Router
where
    C: ComandosUsuarios + 'static,
    Q: ConsultasUsuarios + 'static,
{
    let de_comandos = Router::new()
        .route("/v1/empresas/{empresa_id}/usuarios", post(comandos::agregar::<C>))
        .route(
            "/v1/empresas/{empresa_id}/usuarios/{usuario_id}",
            patch(comandos::cambiar_rol::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/usuarios/{usuario_id}/suspender",
            post(comandos::suspender::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/usuarios/{usuario_id}/activar",
            post(comandos::activar::<C>),
        )
        .with_state(comandos);
    let de_consultas = Router::new()
        .route("/v1/empresas/{empresa_id}/roles", get(consultas::roles::<Q>))
        .route("/v1/empresas/{empresa_id}/usuarios", get(consultas::listar::<Q>))
        .route(
            "/v1/empresas/{empresa_id}/usuarios/{usuario_id}",
            get(consultas::ver::<Q>),
        )
        .with_state(consultas);
    de_comandos.merge(de_consultas)
}

/// Ids de una ruta con empresa y persona. Los usan los handlers de los dos lados.
pub(crate) fn ids((empresa, usuario): (Uuid, Uuid)) -> (EmpresaId, UsuarioId) {
    (EmpresaId::desde(empresa), UsuarioId::desde(usuario))
}
