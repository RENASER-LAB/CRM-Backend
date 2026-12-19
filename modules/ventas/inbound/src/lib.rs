//! Adaptador HTTP de ventas: lee el pedido, llama a un caso de uso y arma la respuesta (ARCH-02). Todas las rutas cuelgan de una
//! empresa (`/v1/empresas/{empresa_id}/…`). Los `POST` y `PATCH` están en `comandos` y los `GET` en `consultas`. La captura de un
//! pago llega como cuerpo crudo de la imagen (sin multipart, que pediría un crate nuevo) con un tope de tamaño solo en esa ruta.

mod comandos;
mod consultas;
mod dto;
mod error;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::routing::{get, patch, post};
use std::sync::Arc;
use ventas_application::{ComandosVentas, ConsultasVentas, MAX_BYTES_CAPTURA};

/// Las rutas de ventas de una empresa: los comandos y las consultas que les pasa `apps/api`. Cada lado tiene su propio estado y
/// las rutas de los dos se juntan.
pub fn rutas<C, Q>(comandos: Arc<C>, consultas: Arc<Q>) -> Router
where
    C: ComandosVentas + 'static,
    Q: ConsultasVentas + 'static,
{
    let de_comandos = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/productos",
            post(comandos::crear_producto::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/productos/{producto_id}",
            patch(comandos::cambiar_producto::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/pedidos/{pedido_id}/enlaces",
            post(comandos::registrar_enlace::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/pedidos/{pedido_id}/anulacion",
            post(comandos::anular_pedido::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/pedidos/{pedido_id}/pagos",
            post(comandos::registrar_pago::<C>).layer(DefaultBodyLimit::max(MAX_BYTES_CAPTURA)),
        )
        .route(
            "/v1/empresas/{empresa_id}/pagos/{pago_id}/revision",
            post(comandos::revisar_pago::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/pagos/{pago_id}/reembolsos",
            post(comandos::registrar_reembolso::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/reembolsos/{reembolso_id}/aprobacion",
            post(comandos::aprobar_reembolso::<C>),
        )
        .route(
            "/v1/empresas/{empresa_id}/reembolsos/{reembolso_id}/rechazo",
            post(comandos::rechazar_reembolso::<C>),
        )
        .with_state(comandos);
    let de_consultas = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/productos",
            get(consultas::productos::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/pagos/{pago_id}/captura",
            get(consultas::captura::<Q>),
        )
        .with_state(consultas);
    de_comandos.merge(de_consultas)
}
