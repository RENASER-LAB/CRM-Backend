//! Los comandos de pagos: registrar una captura y revisarla (validar o rechazar). Exigen `pagos:validar`. Al aprobar un pago
//! que lleva el cobro a la separación, el pedido queda confirmado en la misma transacción.

use super::acceso::{decidir, persona_del_equipo};
use super::comandos::ServicioComandosVentas;
use super::error::ErrorServicioVentas;
use crate::ports::inbound::{DatosPago, Revision};
use crate::ports::outbound::{
    AlmacenDeCapturas, AlmacenVentas, Cambio, ConsultaEmpresa, LeerMarcasVisibles, Objetivo, PedidoCargado,
    Reloj, SeparacionDelPedido,
};
use crate::vista::PagoVista;
use kernel::{Actor, Autor, EmpresaId, Permiso};
use time::OffsetDateTime;
use uuid::Uuid;
use ventas_api::{EnlacePagoId, PagoId, PedidoId};
use ventas_domain::{Cobro, ErrorVentas, EstadoPago, EstadoPedido, Monto, Pago, Reembolso, Separacion, Via};

/// El número de operación más largo que se acepta, en caracteres.
const MAX_ID_EXTERNO: usize = 200;

impl From<&Pago> for PagoVista {
    /// Copia el pago a texto plano; `pedido_confirmado` empieza en `false` y lo cambia quien confirmó el pedido.
    fn from(p: &Pago) -> Self {
        Self {
            id: PagoId::desde(p.id()),
            via: p.via().como_texto(),
            monto_centimos: p.monto().centimos(),
            estado: p.estado().como_texto(),
            pedido_confirmado: false,
            recibido_en: p.recibido_en(),
        }
    }
}

/// Valida el número de operación: sin espacios de más y de 1 a [`MAX_ID_EXTERNO`] caracteres; vacío es «sin número».
fn id_externo_valido(texto: Option<&str>) -> Result<Option<String>, ErrorVentas> {
    let Some(texto) = texto.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    if texto.chars().count() > MAX_ID_EXTERNO {
        return Err(ErrorVentas::dato("id_externo", "es de hasta 200 caracteres"));
    }
    Ok(Some(texto.to_owned()))
}

/// Los datos ya validados de una captura por registrar.
pub(super) struct PagoPorRegistrar {
    pub monto_centimos: i64,
    pub enlace: Option<EnlacePagoId>,
    pub id_externo: Option<String>,
    pub comprobante: Option<Uuid>,
}

/// Decide el registro de una captura dentro de la transacción: el pedido no puede estar anulado y el monto es mayor que 0, en la
/// moneda del pedido. La comparten el registro que hace el equipo y la captura que sube la persona en la página de pago.
pub(super) fn decidir_registro(
    c: &PedidoCargado,
    id: Uuid,
    via: Via,
    d: PagoPorRegistrar,
    ahora: OffsetDateTime,
) -> Result<Cambio, ErrorVentas> {
    if c.pedido.estado() == EstadoPedido::Anulado {
        return Err(ErrorVentas::dato("pedido", "está anulado"));
    }
    let monto = Monto::nuevo(d.monto_centimos, c.pedido.moneda())?;
    if monto.es_cero() {
        return Err(ErrorVentas::dato("monto", "debe ser mayor que 0"));
    }
    Ok(Cambio::PagoRegistrado {
        pago: Pago::recibir(id, via, monto, ahora),
        enlace: d.enlace,
        id_externo: d.id_externo,
        comprobante: d.comprobante,
    })
}

/// El cobro del pedido con sus pagos y reembolsos tal como están en `c`, con la `separacion` dada (100 si el pedido no es de un
/// evento). Lo usan la revisión, los reembolsos y la
/// captura de la página de pago.
pub(super) fn cobro_de(c: &PedidoCargado, pagos: &[Pago], separacion: u8) -> Result<Cobro, ErrorVentas> {
    let reembolsos: Vec<Reembolso> = c.reembolsos.iter().map(|r| r.reembolso.clone()).collect();
    Cobro::calcular(
        c.pedido.total(),
        pagos,
        &reembolsos,
        Separacion::nueva(separacion)?,
        None,
    )
}

/// Decide la revisión de `pago` dentro de la transacción: lo aprueba o rechaza y dice si el pedido pasa a confirmado.
fn decidir_revision(
    c: &PedidoCargado,
    pago: PagoId,
    revision: Revision,
    por: kernel::UsuarioId,
    ahora: OffsetDateTime,
    separacion: u8,
) -> Result<Cambio, ErrorVentas> {
    // Un pedido anulado (por ejemplo, su inscripción se canceló) no aprueba ningún pago; sí se puede rechazar la captura que
    // quedó por revisar, para que no espere para siempre (aclarado 22 de la spec 020).
    if c.pedido.estado() == EstadoPedido::Anulado && revision == Revision::Aprobar {
        return Err(ErrorVentas::dato(
            "pedido",
            "está anulado: sus pagos no se aprueban",
        ));
    }
    let mut pagos = c.pagos.clone();
    let pago = pagos
        .iter_mut()
        .find(|p| p.id() == pago.valor())
        .ok_or(ErrorVentas::dato("pago", "no es de este pedido"))?;
    match revision {
        Revision::Aprobar => pago.aprobar(por, ahora)?,
        Revision::Rechazar => pago.rechazar(por, ahora)?,
    }
    let revisado = *pago;
    let confirma = revisado.estado() == EstadoPago::Aprobado
        && c.pedido.estado() == EstadoPedido::Abierto
        && cobro_de(c, &pagos, separacion)?.alcanza_separacion();
    Ok(Cambio::PagoRevisado {
        pago: revisado,
        confirma_pedido: confirma,
    })
}

impl<A, E, R, S, V, K> ServicioComandosVentas<A, E, R, S, V, K>
where
    A: AlmacenVentas,
    E: ConsultaEmpresa,
    R: Reloj,
    S: SeparacionDelPedido,
    V: LeerMarcasVisibles,
    K: AlmacenDeCapturas,
{
    /// Registra una captura por revisar. Las pasarelas no pasan por aquí: registran sus pagos solas y nacen aprobados.
    pub(super) async fn hacer_registrar_pago(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        pedido: PedidoId,
        d: DatosPago,
    ) -> Result<PagoVista, ErrorServicioVentas> {
        decidir(&self.empresas, actor, empresa, Permiso::PagosValidar, true).await?;
        self.exigir_objetivo(actor, empresa, Objetivo::Pedido(pedido), "el pedido")
            .await?;
        self.guardar_pago(actor, empresa, pedido, d).await
    }

    /// Valida y guarda el pago bajo bloqueo del pedido, SIN volver a comprobar permiso ni marcas: quien lo llama ya lo hizo
    /// ([`Self::hacer_registrar_pago`] y el registro con captura), así no se repiten esos viajes a la base.
    pub(super) async fn guardar_pago(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        pedido: PedidoId,
        d: DatosPago,
    ) -> Result<PagoVista, ErrorServicioVentas> {
        let via = Via::desde_texto(&d.via)?;
        if via.es_pasarela() {
            return Err(ErrorVentas::dato("via", "las pasarelas registran sus pagos solas").into());
        }
        let por_registrar = PagoPorRegistrar {
            monto_centimos: d.monto_centimos,
            enlace: d.enlace_pago_id,
            id_externo: id_externo_valido(d.id_externo.as_deref())?,
            comprobante: d.comprobante_id,
        };
        let ahora = self.reloj.ahora();
        let cambio = self
            .almacen
            .sobre_pedido(
                &Autor::equipo(actor),
                empresa,
                Objetivo::Pedido(pedido),
                move |c, id| decidir_registro(c, id, via, por_registrar, ahora),
            )
            .await?;
        match cambio {
            Cambio::PagoRegistrado { pago, .. } => Ok((&pago).into()),
            _ => Err(ErrorServicioVentas::NoExiste("el pago")),
        }
    }

    /// Valida o rechaza el pago bajo bloqueo del pedido. La separación se pregunta antes, fuera de la transacción (ARCH-06).
    pub(super) async fn hacer_revisar_pago(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        pago: PagoId,
        revision: Revision,
    ) -> Result<PagoVista, ErrorServicioVentas> {
        decidir(&self.empresas, actor, empresa, Permiso::PagosValidar, true).await?;
        self.exigir_objetivo(actor, empresa, Objetivo::Pago(pago), "el pago")
            .await?;
        let por = persona_del_equipo(actor, empresa).ok_or(ErrorServicioVentas::SinPersona)?;
        let pedido = self
            .almacen
            .de_pago(empresa, pago)
            .await?
            .ok_or(ErrorServicioVentas::NoExiste("el pago"))?;
        let items = self.almacen.items_de(empresa, pedido).await?;
        let separacion = self.separacion.porcentaje(empresa, &items).await?.unwrap_or(100);
        let ahora = self.reloj.ahora();
        let cambio = self
            .almacen
            .sobre_pedido(
                &Autor::equipo(actor),
                empresa,
                Objetivo::Pago(pago),
                move |c, _| decidir_revision(c, pago, revision, por, ahora, separacion),
            )
            .await?;
        match cambio {
            Cambio::PagoRevisado {
                pago,
                confirma_pedido,
            } => Ok(PagoVista {
                pedido_confirmado: confirma_pedido,
                ..(&pago).into()
            }),
            _ => Err(ErrorServicioVentas::NoExiste("el pago")),
        }
    }
}
