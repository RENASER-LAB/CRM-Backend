//! Adaptador HTTP de usuarios: lee el pedido, llama a un caso de uso y arma la respuesta (ARCH-02). Las rutas cuelgan de
//! una empresa (`/v1/empresas/{empresa_id}/…`), salvo el catálogo `/v1/permisos`. Los `POST`, `PATCH` y `PUT` están en
//! `comandos` y los `GET` en `consultas`.

mod comandos;
mod consultas;
mod dto;
mod error;
mod invitaciones;

pub use invitaciones::rutas_invitaciones;

use axum::Router;
use axum::routing::{get, patch, post, put};
use kernel::{EmpresaId, UsuarioId};
use std::sync::Arc;
use usuarios_application::{ComandosMarcasDePersona, ComandosUsuarios, ConsultasUsuarios};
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
        .route(
            "/v1/empresas/{empresa_id}/roles/{rol_id}/permisos",
            put(comandos::cambiar_permisos::<C>),
        )
        .with_state(comandos);
    let de_consultas = Router::new()
        .route("/v1/permisos", get(consultas::catalogo::<Q>))
        .route("/v1/empresas/{empresa_id}/roles", get(consultas::roles::<Q>))
        .route(
            "/v1/empresas/{empresa_id}/roles/{rol_id}/permisos",
            get(consultas::permisos_de_rol::<Q>),
        )
        .route("/v1/empresas/{empresa_id}/usuarios", get(consultas::listar::<Q>))
        .route(
            "/v1/empresas/{empresa_id}/usuarios/{usuario_id}",
            get(consultas::ver::<Q>),
        )
        .with_state(consultas);
    de_comandos.merge(de_consultas)
}

/// Las rutas de las marcas de una persona (`…/usuarios/{usuario_id}/marcas`): el `PUT` es de comandos y el `GET`, de
/// consultas. Van aparte de [`rutas`] porque el comando de asignar marcas es otro servicio; `apps/api` las junta.
pub fn rutas_de_marcas<C, Q>(comandos: Arc<C>, consultas: Arc<Q>) -> Router
where
    C: ComandosMarcasDePersona + 'static,
    Q: ConsultasUsuarios + 'static,
{
    Router::new()
        .route(
            "/v1/empresas/{empresa_id}/usuarios/{usuario_id}/marcas",
            put(comandos::asignar_marcas::<C>).with_state(comandos),
        )
        .route(
            "/v1/empresas/{empresa_id}/usuarios/{usuario_id}/marcas",
            get(consultas::ver_marcas::<Q>).with_state(consultas),
        )
}

/// Ids de una ruta con empresa y persona. Los usan los handlers de los dos lados.
pub(crate) fn ids((empresa, usuario): (Uuid, Uuid)) -> (EmpresaId, UsuarioId) {
    (EmpresaId::desde(empresa), UsuarioId::desde(usuario))
}
