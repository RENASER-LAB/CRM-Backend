//! Adaptador HTTP de ventas: lee el pedido, llama a un caso de uso y arma la respuesta (ARCH-02). Las rutas con sesión cuelgan de una
//! empresa (`/v1/empresas/{empresa_id}/…`). Los `POST` y `PATCH` están en `comandos` y los `GET` en `consultas`. La captura de un
//! pago llega como cuerpo crudo de la imagen (sin multipart, que pediría un crate nuevo) con un tope de tamaño solo en esa ruta.

mod cobros;
mod comandos;
mod consultas;
mod dto;
mod error;
mod pagina;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::routing::{get, patch, post};
use std::sync::Arc;
use ventas_application::{
    AjustesDeCobro, CapturaPublica, ComandosVentas, ConsultasVentas, EnlacesDePagina, MAX_BYTES_CAPTURA,
    PaginaPublica,
};

/// Las rutas de ventas de una empresa: los comandos y las consultas que les pasa `apps/api`. Cada lado tiene su propio estado y
/// las rutas de los dos se juntan.
pub fn rutas<C, Q, P>(comandos: Arc<C>, consultas: Arc<Q>, paginas: Arc<P>) -> Router
where
    C: ComandosVentas + 'static,
    P: EnlacesDePagina + 'static,
    Q: ConsultasVentas + 'static,
{
    let de_enlaces = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/pedidos/{pedido_id}/enlaces",
            post(comandos::registrar_enlace::<C, P>),
        )
        .with_state((Arc::clone(&comandos), paginas));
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
    de_comandos.merge(de_consultas).merge(de_enlaces)
}

/// Las rutas de los ajustes de cobro, con sesión: las de toda la empresa y las de una marca.
pub fn rutas_de_cobros<A: AjustesDeCobro + 'static>(ajustes: Arc<A>) -> Router {
    Router::new()
        .route(
            "/v1/empresas/{empresa_id}/cobros",
            get(cobros::ver_de_empresa::<A>).put(cobros::guardar_de_empresa::<A>),
        )
        .route(
            "/v1/empresas/{empresa_id}/marcas/{marca_id}/cobros",
            get(cobros::ver_de_marca::<A>).put(cobros::guardar_de_marca::<A>),
        )
        .route(
            "/v1/empresas/{empresa_id}/cobros/qr",
            get(cobros::ver_qr_de_empresa::<A>)
                .put(cobros::subir_qr_de_empresa::<A>)
                .layer(DefaultBodyLimit::max(MAX_BYTES_CAPTURA)),
        )
        .route(
            "/v1/empresas/{empresa_id}/marcas/{marca_id}/cobros/qr",
            get(cobros::ver_qr_de_marca::<A>)
                .put(cobros::subir_qr_de_marca::<A>)
                .layer(DefaultBodyLimit::max(MAX_BYTES_CAPTURA)),
        )
        .with_state(ajustes)
}

/// Cuántas capturas se reciben a la vez desde la página pública: con el tope de cada una, acota la memoria a 40 MiB.
const CAPTURAS_A_LA_VEZ: usize = 8;

/// Las rutas de la página de pago (spec 029). Van FUERA de la sesión: las protege el código, que no se adivina, un tope de tamaño y otro
/// de capturas a la vez.
pub fn rutas_publicas<P, K>(pagina: Arc<P>, capturas: Arc<K>) -> Router
where
    P: PaginaPublica + 'static,
    K: CapturaPublica + 'static,
{
    let subir = Router::new()
        .route(
            "/v1/pagar/{codigo}/captura",
            post(pagina::subir_captura::<K>).layer(DefaultBodyLimit::max(MAX_BYTES_CAPTURA)),
        )
        .with_state(capturas);
    Router::new()
        .route("/v1/pagar/{codigo}", get(pagina::ver::<P>))
        .route("/v1/pagar/{codigo}/qr", get(pagina::qr::<P>))
        .with_state(pagina)
        .merge(plataforma::http::con_tope_a_la_vez(subir, CAPTURAS_A_LA_VEZ))
}
