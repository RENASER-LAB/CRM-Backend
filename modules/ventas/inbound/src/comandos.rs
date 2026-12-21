//! Handlers de los comandos de ventas (`POST` y `PATCH`): cada uno llama a un caso de uso de [`ComandosVentas`]. Todo cuelga de
//! una empresa (`/v1/empresas/{empresa_id}/…`) y exige sesión; el permiso y las marcas que se ven los decide el caso de uso.

use crate::dto::{
    CambiarProductoDto, CrearProductoDto, EnlaceDto, OrdenDeEnlace, PagoConCapturaQuery, PagoDto,
    ProductoDto, RechazarReembolsoDto, ReembolsoDto, RegistrarEnlaceDto, RegistrarReembolsoDto,
    RevisarPagoDto,
};
use crate::error::a_http;
use crate::pagina::tipo_declarado;
use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::extract::rejection::BytesRejection;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use kernel::EmpresaId;
use plataforma::http::{ActorActual, ConsultaValida, ErrorHttp, JsonValido, RutaValida};
use std::sync::Arc;
use uuid::Uuid;
use ventas_api::{PagoId, PedidoId, ProductoId, ReembolsoId};
use ventas_application::{ComandosVentas, DatosPagoConCaptura, EnlacesDePagina};

/// `POST …/productos`: crea un producto en borrador con [`ComandosVentas::crear_producto`] y responde 201 con `Location`.
pub(crate) async fn crear_producto<C: ComandosVentas>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    JsonValido(d): JsonValido<CrearProductoDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let p = comandos
        .crear_producto(&actor, EmpresaId::desde(empresa), d.into())
        .await
        .map_err(a_http)?;
    let ubicacion = format!("/v1/empresas/{empresa}/productos/{}", p.id.valor());
    Ok((
        StatusCode::CREATED,
        [(header::LOCATION, ubicacion)],
        Json(ProductoDto::from(p)),
    ))
}

/// `PATCH …/productos/{p}`: cambia nombre, precio o responsable con [`ComandosVentas::editar_producto`] y, si viene `estado`, lo
/// avanza con [`ComandosVentas::cambiar_estado_producto`]. Sin ningún campo, 422.
pub(crate) async fn cambiar_producto<C: ComandosVentas>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, producto)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<CambiarProductoDto>,
) -> Result<Json<ProductoDto>, ErrorHttp> {
    let (empresa, producto) = (EmpresaId::desde(empresa), ProductoId::desde(producto));
    if !d.trae_cambios() && d.estado().is_none() {
        return Err(ErrorHttp::dato_invalido(
            "cuerpo",
            "Envía al menos un campo para cambiar.",
        ));
    }
    let mut vista = None;
    if d.trae_cambios() {
        vista = Some(
            comandos
                .editar_producto(&actor, empresa, producto, d.cambios())
                .await
                .map_err(a_http)?,
        );
    }
    if let Some(estado) = d.estado() {
        vista = Some(
            comandos
                .cambiar_estado_producto(&actor, empresa, producto, estado)
                .await
                .map_err(a_http)?,
        );
    }
    vista.map(|v| Json(v.into())).ok_or_else(ErrorHttp::interno)
}

/// `POST …/pedidos/{p}/enlaces`: con `url` anota un enlace hecho a mano ([`ComandosVentas::registrar_enlace`]); sin ella crea el de la
/// página de pago ([`EnlacesDePagina::crear_enlace_de_pagina`]). Responde 201.
pub(crate) async fn registrar_enlace<C: ComandosVentas, P: EnlacesDePagina>(
    State((comandos, paginas)): State<(Arc<C>, Arc<P>)>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, pedido)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<RegistrarEnlaceDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let (empresa, pedido) = (EmpresaId::desde(empresa), PedidoId::desde(pedido));
    let e = match d.a_orden()? {
        OrdenDeEnlace::Anotar(datos) => comandos.registrar_enlace(&actor, empresa, pedido, datos).await,
        OrdenDeEnlace::DePagina(datos) => {
            paginas
                .crear_enlace_de_pagina(&actor, empresa, pedido, datos)
                .await
        }
    }
    .map_err(a_http)?;
    Ok((StatusCode::CREATED, Json(EnlaceDto::from(e))))
}

/// `POST …/pedidos/{p}/anulacion`: anula el pedido con [`ComandosVentas::anular_pedido`] y responde 204.
pub(crate) async fn anular_pedido<C: ComandosVentas>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, pedido)): RutaValida<(Uuid, Uuid)>,
) -> Result<StatusCode, ErrorHttp> {
    comandos
        .anular_pedido(&actor, EmpresaId::desde(empresa), PedidoId::desde(pedido))
        .await
        .map_err(a_http)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST …/pedidos/{p}/pagos?via=…&monto_centimos=…&operacion=…`: el cuerpo es la imagen de la captura (PNG, JPEG o WEBP, con su
/// `Content-Type`). Registra el pago por revisar con [`ComandosVentas::registrar_pago_con_captura`] y responde 201. El caso de uso
/// comprueba permiso y pedido ANTES de guardar los bytes; aquí solo se arma la orden.
pub(crate) async fn registrar_pago<C: ComandosVentas>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, pedido)): RutaValida<(Uuid, Uuid)>,
    ConsultaValida(q): ConsultaValida<PagoConCapturaQuery>,
    cabeceras: HeaderMap,
    cuerpo: Result<Bytes, BytesRejection>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let bytes = cuerpo.map_err(|_| ErrorHttp::demasiado_grande())?;
    let datos = DatosPagoConCaptura {
        via: q.via,
        monto_centimos: q.monto_centimos,
        id_externo: q.operacion,
        content_type: tipo_declarado(&cabeceras),
        bytes: bytes.to_vec(),
    };
    let p = comandos
        .registrar_pago_con_captura(&actor, EmpresaId::desde(empresa), PedidoId::desde(pedido), datos)
        .await
        .map_err(a_http)?;
    Ok((StatusCode::CREATED, Json(PagoDto::from(p))))
}

/// `POST …/pagos/{p}/revision`: aprueba o rechaza un pago por revisar con [`ComandosVentas::revisar_pago`].
pub(crate) async fn revisar_pago<C: ComandosVentas>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, pago)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<RevisarPagoDto>,
) -> Result<Json<PagoDto>, ErrorHttp> {
    let revision = d
        .revision()
        .ok_or_else(|| ErrorHttp::dato_invalido("decision", "Usa «aprobar» o «rechazar»."))?;
    let p = comandos
        .revisar_pago(&actor, EmpresaId::desde(empresa), PagoId::desde(pago), revision)
        .await
        .map_err(a_http)?;
    Ok(Json(p.into()))
}

/// `POST …/pagos/{p}/reembolsos`: pide la devolución de un pago aprobado con [`ComandosVentas::registrar_reembolso`] y responde 201.
pub(crate) async fn registrar_reembolso<C: ComandosVentas>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, pago)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<RegistrarReembolsoDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let r = comandos
        .registrar_reembolso(&actor, EmpresaId::desde(empresa), PagoId::desde(pago), d.into())
        .await
        .map_err(a_http)?;
    Ok((StatusCode::CREATED, Json(ReembolsoDto::from(r))))
}

/// `POST …/reembolsos/{r}/rechazo`: rechaza la devolución pendiente con su motivo, con [`ComandosVentas::rechazar_reembolso`];
/// nunca quien la pidió. Su monto queda libre (aclarado 24).
pub(crate) async fn rechazar_reembolso<C: ComandosVentas>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, reembolso)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<RechazarReembolsoDto>,
) -> Result<Json<ReembolsoDto>, ErrorHttp> {
    let r = comandos
        .rechazar_reembolso(
            &actor,
            EmpresaId::desde(empresa),
            ReembolsoId::desde(reembolso),
            d.motivo,
        )
        .await
        .map_err(a_http)?;
    Ok(Json(r.into()))
}

/// `POST …/reembolsos/{r}/aprobacion`: aprueba la devolución con [`ComandosVentas::aprobar_reembolso`]; nunca quien la pidió.
pub(crate) async fn aprobar_reembolso<C: ComandosVentas>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, reembolso)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<ReembolsoDto>, ErrorHttp> {
    let r = comandos
        .aprobar_reembolso(&actor, EmpresaId::desde(empresa), ReembolsoId::desde(reembolso))
        .await
        .map_err(a_http)?;
    Ok(Json(r.into()))
}
