//! Adaptadores de entrada de IA (spec 025): las rutas HTTP de los documentos de la biblioteca
//! (`/v1/empresas/{empresa_id}/documentos…`) y el trabajador supervisado que calcula sus vectores. Leen el pedido, llaman a un
//! caso de uso y arman la respuesta (ARCH-02). Los `POST` y `PUT` están en `comandos` y los `GET` en `consultas`.

mod comandos;
mod consultas;
mod dto;
mod error;
pub mod trabajador;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post, put};
use ia_application::{ComandosDocumentos, ConsultasDocumentos, DocumentoId, MAX_BYTES_DOCUMENTO};
use kernel::EmpresaId;
use std::sync::Arc;
use uuid::Uuid;

/// Tope del cuerpo de `POST …/documentos`: el texto puede tener hasta 1 MiB y el JSON lo escapa; el doble da holgura. Solo
/// vale en esa ruta: las demás siguen con el tope común de `plataforma` (axum: `DefaultBodyLimit` por ruta).
pub const TOPE_CUERPO_DOCUMENTO: usize = 2 * MAX_BYTES_DOCUMENTO;

/// Las rutas de documentos de una empresa con los comandos y las consultas que les pasa `apps/api`. Subir, cambiar roles,
/// archivar, reactivar y reintentar piden `documentos:manejar`; listar y ver, `documentos:ver` (lo decide el caso de uso).
/// Buscar no es una ruta: la usa el agente por `ia_api::RecuperacionIa` en nombre de una persona.
pub fn rutas<C, Q>(comandos: Arc<C>, consultas: Arc<Q>) -> Router
where
    C: ComandosDocumentos + 'static,
    Q: ConsultasDocumentos + 'static,
{
    let de_comandos = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/documentos",
            post(comandos::subir::<C>).layer(DefaultBodyLimit::max(TOPE_CUERPO_DOCUMENTO)),
        )
        .route(
            "/v1/empresas/{empresa_id}/documentos/{documento_id}/roles",
            put(comandos::cambiar_roles::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/documentos/{documento_id}/archivar",
            post(comandos::archivar::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/documentos/{documento_id}/reactivar",
            post(comandos::reactivar::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/documentos/{documento_id}/reintentar",
            post(comandos::reintentar::<C>),
        )
        .with_state(comandos);
    let de_consultas = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/documentos",
            get(consultas::listar::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/documentos/{documento_id}",
            get(consultas::ver::<Q>),
        )
        .with_state(consultas);
    de_comandos.merge(de_consultas)
}

/// Ids de una ruta con empresa y documento. Los usan los handlers de los dos lados.
pub(crate) fn ids((empresa, documento): (Uuid, Uuid)) -> (EmpresaId, DocumentoId) {
    (EmpresaId::desde(empresa), DocumentoId::desde(documento))
}
