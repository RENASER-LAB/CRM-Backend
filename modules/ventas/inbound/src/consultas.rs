//! Handlers de las consultas de ventas (`GET`): llaman a [`ConsultasVentas`], que solo lee. La lista de productos trae solo los
//! de las marcas que ve la persona; la captura de un pago se entrega con cabeceras que impiden que el navegador la adivine, la
//! guarde o la comparta.

use crate::dto::ListaProductosDto;
use crate::error::a_http;
use axum::Json;
use axum::extract::State;
use axum::http::{HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use kernel::EmpresaId;
use plataforma::http::{ActorActual, ErrorHttp, RutaValida};
use std::sync::Arc;
use uuid::Uuid;
use ventas_api::PagoId;
use ventas_application::ConsultasVentas;

/// `GET …/productos`: los productos de las marcas que ve quien pregunta, con [`ConsultasVentas::listar_productos`].
pub(crate) async fn productos<Q: ConsultasVentas>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
) -> Result<Json<ListaProductosDto>, ErrorHttp> {
    let lista = consultas
        .listar_productos(&actor, EmpresaId::desde(empresa))
        .await
        .map_err(a_http)?;
    Ok(Json(lista.into()))
}

/// `GET …/pagos/{p}/captura`: la imagen de la captura con [`ConsultasVentas::ver_captura`]. El `Content-Type` lo fijamos nosotros
/// según los bytes, con `nosniff`, y nunca se guarda en cachés compartidas ni del navegador.
pub(crate) async fn captura<Q: ConsultasVentas>(
    State(consultas): State<Arc<Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, pago)): RutaValida<(Uuid, Uuid)>,
) -> Result<Response, ErrorHttp> {
    let c = consultas
        .ver_captura(&actor, EmpresaId::desde(empresa), PagoId::desde(pago))
        .await
        .map_err(a_http)?;
    let cabeceras = [
        (header::CONTENT_TYPE, HeaderValue::from_static(c.mime)),
        (
            HeaderName::from_static("x-content-type-options"),
            HeaderValue::from_static("nosniff"),
        ),
        (
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        ),
    ];
    Ok((StatusCode::OK, cabeceras, c.bytes).into_response())
}
