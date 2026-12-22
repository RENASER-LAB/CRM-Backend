//! Handlers de las consultas de eventos (`GET`): llaman a [`ConsultasEventos`], que solo lee y trae solo lo de las marcas que ve
//! quien pregunta. Incluye las vistas de la pantalla de pagos (excepciones, pagos confirmados, cobranza y devoluciones por aprobar).

use crate::dto::{
    EventoRespuesta, FiltroCobranza, FiltroEventos, FiltroLimite, FiltroPuerta, ListaCobranza,
    ListaDevoluciones, ListaEspera, ListaEventos, ListaExcepciones, ListaInscritos, ListaPagos,
    PuertaRespuesta, ResumenRespuesta,
};
use crate::error::a_http;
use axum::Json;
use axum::extract::State;
use eventos_api::ProductoId;
use eventos_application::{ConsultasEventos, ErrorDeEventos};
use kernel::EmpresaId;
use plataforma::http::{ActorActual, ConsultaValida, ErrorHttp, RutaValida};
use std::sync::Arc;
use uuid::Uuid;

/// `GET …/eventos?periodo=…`: los eventos próximos o realizados con [`ConsultasEventos::eventos`].
pub(crate) async fn eventos<Q: ConsultasEventos>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(f): ConsultaValida<FiltroEventos>,
) -> Result<Json<ListaEventos>, ErrorHttp> {
    let periodo = f.periodo().map_err(|e| a_http(ErrorDeEventos::Regla(e)))?;
    let lista = consultas
        .eventos(&actor, EmpresaId::desde(empresa), periodo, f.limite())
        .await
        .map_err(a_http)?;
    Ok(Json(ListaEventos {
        eventos: lista.into_iter().map(Into::into).collect(),
    }))
}

/// `GET …/eventos/resumen`: los totales de la pantalla con [`ConsultasEventos::resumen`].
pub(crate) async fn resumen<Q: ConsultasEventos>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
) -> Result<Json<ResumenRespuesta>, ErrorHttp> {
    let r = consultas
        .resumen(&actor, EmpresaId::desde(empresa))
        .await
        .map_err(a_http)?;
    Ok(Json(r.into()))
}

/// `GET …/eventos/{p}`: un evento con [`ConsultasEventos::evento`].
pub(crate) async fn evento<Q: ConsultasEventos>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, producto)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<EventoRespuesta>, ErrorHttp> {
    let e = consultas
        .evento(&actor, EmpresaId::desde(empresa), ProductoId::desde(producto))
        .await
        .map_err(a_http)?;
    Ok(Json(e.into()))
}

/// `GET …/eventos/{p}/inscripciones`: los inscritos con su persona y su cobro, con [`ConsultasEventos::inscritos`].
pub(crate) async fn inscritos<Q: ConsultasEventos>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, producto)): RutaValida<(Uuid, Uuid)>,
    ConsultaValida(f): ConsultaValida<FiltroLimite>,
) -> Result<Json<ListaInscritos>, ErrorHttp> {
    let lista = consultas
        .inscritos(
            &actor,
            EmpresaId::desde(empresa),
            ProductoId::desde(producto),
            f.limite(),
        )
        .await
        .map_err(a_http)?;
    Ok(Json(ListaInscritos {
        inscripciones: lista.into_iter().map(Into::into).collect(),
    }))
}

/// `GET …/eventos/{p}/lista-espera`: la cola con su orden y sus ofertas, con [`ConsultasEventos::lista_de_espera`].
pub(crate) async fn lista_de_espera<Q: ConsultasEventos>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, producto)): RutaValida<(Uuid, Uuid)>,
    ConsultaValida(f): ConsultaValida<FiltroLimite>,
) -> Result<Json<ListaEspera>, ErrorHttp> {
    let lista = consultas
        .lista_de_espera(
            &actor,
            EmpresaId::desde(empresa),
            ProductoId::desde(producto),
            f.limite(),
        )
        .await
        .map_err(a_http)?;
    Ok(Json(ListaEspera {
        espera: lista.into_iter().map(Into::into).collect(),
    }))
}

/// `GET …/eventos/{p}/puerta?buscar=…`: el contador de la puerta y lo que coincide, con [`ConsultasEventos::puerta`].
pub(crate) async fn puerta<Q: ConsultasEventos>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, producto)): RutaValida<(Uuid, Uuid)>,
    ConsultaValida(f): ConsultaValida<FiltroPuerta>,
) -> Result<Json<PuertaRespuesta>, ErrorHttp> {
    let (texto, limite) = f.partes().map_err(|e| a_http(ErrorDeEventos::Regla(e)))?;
    let p = consultas
        .puerta(
            &actor,
            EmpresaId::desde(empresa),
            ProductoId::desde(producto),
            &texto,
            limite,
        )
        .await
        .map_err(a_http)?;
    Ok(Json(PuertaRespuesta {
        llegaron: p.llegaron,
        esperados: p.esperados,
        inscripciones: p.inscritos.into_iter().map(Into::into).collect(),
    }))
}

/// `GET …/pagos/excepciones`: duplicados y montos distintos con [`ConsultasEventos::excepciones_de_pago`].
pub(crate) async fn excepciones<Q: ConsultasEventos>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(f): ConsultaValida<FiltroLimite>,
) -> Result<Json<ListaExcepciones>, ErrorHttp> {
    let lista = consultas
        .excepciones_de_pago(&actor, EmpresaId::desde(empresa), f.limite())
        .await
        .map_err(a_http)?;
    Ok(Json(ListaExcepciones {
        excepciones: lista.into_iter().map(Into::into).collect(),
    }))
}

/// `GET …/pagos/confirmados`: los pagos aprobados, del más nuevo al más viejo, con [`ConsultasEventos::pagos_confirmados`].
pub(crate) async fn confirmados<Q: ConsultasEventos>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(f): ConsultaValida<FiltroLimite>,
) -> Result<Json<ListaPagos>, ErrorHttp> {
    let lista = consultas
        .pagos_confirmados(&actor, EmpresaId::desde(empresa), f.limite())
        .await
        .map_err(a_http)?;
    Ok(Json(ListaPagos {
        pagos: lista.into_iter().map(Into::into).collect(),
    }))
}

/// `GET …/pagos/por-revisar`: las capturas por revisar, de la más nueva a la más vieja, con
/// [`ConsultasEventos::pagos_por_revisar`]; misma forma que los confirmados.
pub(crate) async fn por_revisar<Q: ConsultasEventos>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(f): ConsultaValida<FiltroLimite>,
) -> Result<Json<ListaPagos>, ErrorHttp> {
    let lista = consultas
        .pagos_por_revisar(&actor, EmpresaId::desde(empresa), f.limite())
        .await
        .map_err(a_http)?;
    Ok(Json(ListaPagos {
        pagos: lista.into_iter().map(Into::into).collect(),
    }))
}

/// `GET …/cobranza?etapa=…`: cada inscripción de pago con su etapa, con [`ConsultasEventos::cobranza`].
pub(crate) async fn cobranza<Q: ConsultasEventos>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(f): ConsultaValida<FiltroCobranza>,
) -> Result<Json<ListaCobranza>, ErrorHttp> {
    let (etapa, limite) = f.partes().map_err(|e| a_http(ErrorDeEventos::Regla(e)))?;
    let lista = consultas
        .cobranza(&actor, EmpresaId::desde(empresa), etapa, limite)
        .await
        .map_err(a_http)?;
    Ok(Json(ListaCobranza {
        cobranza: lista.into_iter().map(Into::into).collect(),
    }))
}

/// `GET …/reembolsos/por-aprobar`: las devoluciones que nadie aprobó ni rechazó, primero la que más espera, con
/// [`ConsultasEventos::devoluciones_por_aprobar`]. Aprobarlas y rechazarlas son rutas de ventas.
pub(crate) async fn devoluciones_por_aprobar<Q: ConsultasEventos>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(f): ConsultaValida<FiltroLimite>,
) -> Result<Json<ListaDevoluciones>, ErrorHttp> {
    let lista = consultas
        .devoluciones_por_aprobar(&actor, EmpresaId::desde(empresa), f.limite())
        .await
        .map_err(a_http)?;
    Ok(Json(ListaDevoluciones {
        reembolsos: lista.into_iter().map(Into::into).collect(),
    }))
}
