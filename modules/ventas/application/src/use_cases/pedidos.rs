//! Los comandos del pedido: crearlo con sus ítems, anularlo y registrar un enlace de pago a mano. Exigen
//! `inscripciones:manejar`.

use super::acceso::{decidir, persona_del_equipo};
use super::armado::armar_pedido;
use super::comandos::ServicioComandosVentas;
use super::error::ErrorServicioVentas;
use super::pagos::cobro_de;
use crate::ports::inbound::{DatosEnlace, DatosPedido, MontoDelEnlace};
use crate::ports::outbound::{
    AlmacenDeCapturas, AlmacenVentas, Cambio, CargarProductos, ConsultaEmpresa, CrearPedido,
    LeerMarcasVisibles, Objetivo, PedidoCargado, PedidoPorGuardar, Reloj, SeparacionDelPedido,
};
use crate::vista::{EnlaceVista, PedidoVista};
use kernel::{Actor, Autor, ContactoId, EmpresaId, OportunidadId, Permiso, UsuarioId};
use ventas_api::{EnlacePagoId, ItemNuevo, PedidoId};
use ventas_domain::{EnlacePago, ErrorVentas, Monto};

/// Todo lo que hace falta para crear un pedido de una persona del equipo.
pub(super) struct PedidoPorCrear {
    pub contacto: ContactoId,
    pub oportunidad: Option<OportunidadId>,
    pub creado_por: Option<UsuarioId>,
    pub moneda: String,
    pub items: Vec<ItemNuevo>,
}

/// Arma el pedido con el dominio y lo guarda con [`armar_pedido`] y [`CrearPedido::crear_pedido`].
pub(super) async fn crear_pedido_validado<A: CargarProductos + CrearPedido>(
    almacen: &A,
    autor: &Autor,
    empresa: EmpresaId,
    datos: PedidoPorCrear,
) -> Result<PedidoVista, ErrorServicioVentas> {
    let ids: Vec<_> = datos.items.iter().map(|i| i.producto).collect();
    let productos = almacen.cargar(empresa, &ids).await?;
    let pedido = armar_pedido(&datos.moneda, &datos.items, &productos)?;
    let guardado = almacen
        .crear_pedido(
            autor,
            empresa,
            PedidoPorGuardar {
                pedido: &pedido,
                contacto: datos.contacto,
                oportunidad: datos.oportunidad,
                creado_por: datos.creado_por,
            },
        )
        .await?;
    Ok(PedidoVista {
        id: guardado.id,
        items: guardado.items,
        moneda: pedido.moneda().como_texto(),
        total_centimos: pedido.total().centimos(),
        estado: pedido.estado().como_texto(),
    })
}

/// De cuánto es un enlace nuevo: el total del pedido, lo que falta con lo ya pagado, o un monto a mano. Lo comparten el enlace
/// anotado a mano y el de la página de pago.
pub(super) fn monto_del_enlace(c: &PedidoCargado, monto: MontoDelEnlace) -> Result<Monto, ErrorVentas> {
    let total = c.pedido.total();
    match monto {
        MontoDelEnlace::Total => Ok(total),
        MontoDelEnlace::Otro(centimos) => Monto::nuevo(centimos, total.moneda()),
        MontoDelEnlace::Saldo => Ok(cobro_de(c, &c.pagos, 100)?.saldo()),
    }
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
    /// Crea el pedido de una persona con [`crear_pedido_validado`]; quien lo creó queda en `creado_por` si es del equipo.
    pub(super) async fn hacer_crear_pedido(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        d: DatosPedido,
    ) -> Result<PedidoVista, ErrorServicioVentas> {
        decidir(
            &self.empresas,
            actor,
            empresa,
            Permiso::InscripcionesManejar,
            true,
        )
        .await?;
        let datos = PedidoPorCrear {
            contacto: d.contacto_id,
            oportunidad: d.oportunidad_id,
            creado_por: persona_del_equipo(actor, empresa),
            moneda: d.moneda,
            items: d.items,
        };
        crear_pedido_validado(&self.almacen, &Autor::equipo(actor), empresa, datos).await
    }

    /// Anula el pedido (abierto o confirmado) bajo bloqueo; el dominio rechaza cualquier otro estado.
    pub(super) async fn hacer_anular_pedido(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        pedido: PedidoId,
    ) -> Result<(), ErrorServicioVentas> {
        decidir(
            &self.empresas,
            actor,
            empresa,
            Permiso::InscripcionesManejar,
            true,
        )
        .await?;
        self.exigir_objetivo(actor, empresa, Objetivo::Pedido(pedido), "el pedido")
            .await?;
        self.almacen
            .sobre_pedido(
                &Autor::equipo(actor),
                empresa,
                Objetivo::Pedido(pedido),
                |cargado, _| {
                    let mut p = cargado.pedido.clone();
                    p.anular()?;
                    Ok(Cambio::Anulado)
                },
            )
            .await?;
        Ok(())
    }

    /// Anota el enlace: su monto es el total, el saldo (con lo ya pagado) o uno a mano, validado por [`EnlacePago::nuevo`].
    pub(super) async fn hacer_registrar_enlace(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        pedido: PedidoId,
        d: DatosEnlace,
    ) -> Result<EnlaceVista, ErrorServicioVentas> {
        decidir(
            &self.empresas,
            actor,
            empresa,
            Permiso::InscripcionesManejar,
            true,
        )
        .await?;
        self.exigir_objetivo(actor, empresa, Objetivo::Pedido(pedido), "el pedido")
            .await?;
        let enviado_en = d.enviado.then(|| self.reloj.ahora());
        let cambio = self
            .almacen
            .sobre_pedido(
                &Autor::equipo(actor),
                empresa,
                Objetivo::Pedido(pedido),
                move |c, id| {
                    let total = c.pedido.total();
                    let monto = monto_del_enlace(c, d.monto)?;
                    let enlace = EnlacePago::nuevo(monto, total, &d.url)?;
                    Ok(Cambio::EnlaceRegistrado {
                        id: EnlacePagoId::desde(id),
                        enlace,
                        codigo: None,
                        enviado_en,
                        vence_en: d.vence_en,
                    })
                },
            )
            .await?;
        match cambio {
            Cambio::EnlaceRegistrado { id, enlace, .. } => Ok(EnlaceVista {
                id,
                monto_centimos: enlace.monto().centimos(),
                url: enlace.url().to_owned(),
            }),
            _ => Err(ErrorServicioVentas::NoExiste("el enlace")),
        }
    }
}
