//! Adaptador HTTP de eventos: lee el pedido, llama a un caso de uso y arma la respuesta (ARCH-02). Todas las rutas cuelgan de una
//! empresa (`/v1/empresas/{empresa_id}/…`). Cada área (eventos, inscripciones, puerta, lista de espera y consultas) tiene su
//! propio estado y sus rutas se juntan (axum une los métodos de un mismo camino que vienen de routers distintos). Los handlers no nombran puertos de salida: solo los de entrada de `eventos-application`.

mod comandos;
mod consultas;
mod dto;
mod error;

use axum::Router;
use axum::routing::{get, patch, post};
use eventos_application::{
    ConsultasEventos, GestionDeEspera, GestionDeEventos, GestionDeInscripciones, GestionDePuerta,
};
use std::sync::Arc;

/// Los servicios que reciben las rutas, uno por área. Los arma `apps/api`.
pub struct Servicios<G, I, P, E, Q> {
    pub eventos: Arc<G>,
    pub inscripciones: Arc<I>,
    pub puerta: Arc<P>,
    pub espera: Arc<E>,
    pub consultas: Arc<Q>,
}

/// Las rutas de eventos, inscripciones, puerta, lista de espera y las vistas de pagos de una empresa.
pub fn rutas<G, I, P, E, Q>(s: Servicios<G, I, P, E, Q>) -> Router
where
    G: GestionDeEventos + 'static,
    I: GestionDeInscripciones + 'static,
    P: GestionDePuerta + 'static,
    E: GestionDeEspera + 'static,
    Q: ConsultasEventos + 'static,
{
    let de_eventos = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/eventos",
            post(comandos::crear_evento::<G, Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/eventos/{producto_id}",
            patch(comandos::editar_evento::<G, Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/eventos/{producto_id}/fechas",
            post(comandos::agregar_fecha::<G, Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/eventos/{producto_id}/fechas/{fecha_id}",
            patch(comandos::editar_fecha::<G, Q>),
        )
        .with_state((Arc::clone(&s.eventos), Arc::clone(&s.consultas)));
    let de_inscripciones = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/inscripciones",
            post(comandos::inscribir::<I>),
        )
        .route(
            "/v1/empresas/{empresa_id}/inscripciones/{inscripcion_id}/cancelacion",
            post(comandos::cancelar::<I>),
        )
        .route(
            "/v1/empresas/{empresa_id}/eventos/{producto_id}/grupo",
            post(comandos::agregar_al_grupo::<I>),
        )
        .with_state(s.inscripciones);
    let de_puerta = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/eventos/{producto_id}/check-in",
            post(comandos::check_in::<P>),
        )
        .route(
            "/v1/empresas/{empresa_id}/inscripciones/{inscripcion_id}/llegada",
            post(comandos::marcar_llegada::<P>).delete(comandos::deshacer_llegada::<P>),
        )
        .with_state(s.puerta);
    let de_espera = Router::new()
        .route(
            "/v1/empresas/{empresa_id}/eventos/{producto_id}/lista-espera",
            post(comandos::anotar::<E>),
        )
        .route(
            "/v1/empresas/{empresa_id}/eventos/{producto_id}/lista-espera/ofrecer",
            post(comandos::ofrecer::<E>),
        )
        .with_state(s.espera);
    let de_consultas = Router::new()
        .route("/v1/empresas/{empresa_id}/eventos", get(consultas::eventos::<Q>))
        .route(
            "/v1/empresas/{empresa_id}/eventos/resumen",
            get(consultas::resumen::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/eventos/{producto_id}",
            get(consultas::evento::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/eventos/{producto_id}/inscripciones",
            get(consultas::inscritos::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/eventos/{producto_id}/lista-espera",
            get(consultas::lista_de_espera::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/eventos/{producto_id}/puerta",
            get(consultas::puerta::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/pagos/excepciones",
            get(consultas::excepciones::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/pagos/confirmados",
            get(consultas::confirmados::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/pagos/por-revisar",
            get(consultas::por_revisar::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/cobranza",
            get(consultas::cobranza::<Q>),
        )
        .route(
            "/v1/empresas/{empresa_id}/reembolsos/por-aprobar",
            get(consultas::devoluciones_por_aprobar::<Q>),
        )
        .with_state(s.consultas);
    de_eventos
        .merge(de_inscripciones)
        .merge(de_puerta)
        .merge(de_espera)
        .merge(de_consultas)
}
