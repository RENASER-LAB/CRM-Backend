//! Los comandos del pedido: crearlo con sus ítems, anularlo y registrar un enlace de pago a mano. Exigen
//! `inscripciones:manejar`.

use super::acceso::{decidir, persona_del_equipo};
use super::comandos::ServicioComandosVentas;
use super::error::ErrorServicioVentas;
use crate::ports::inbound::{DatosEnlace, DatosPedido, MontoDelEnlace};
use crate::ports::outbound::{
    AlmacenVentas, Cambio, CargarProductos, ConsultaEmpresa, CrearPedido, Objetivo, PedidoPorGuardar, Reloj,
    SeparacionDelPedido,
};
use crate::vista::{EnlaceVista, PedidoVista};
use kernel::{Actor, Autor, ContactoId, EmpresaId, OportunidadId, Permiso, UsuarioId};
use ventas_api::{EnlacePagoId, ItemNuevo, PedidoId};
use ventas_domain::{
    Cobro, EnlacePago, ErrorVentas, EstadoProducto, ItemPedido, Moneda, Monto, Pedido, Separacion,
};

/// Todo lo que hace falta para crear un pedido, venga de una persona del equipo o de otro módulo.
pub(super) struct PedidoPorCrear {
    pub contacto: ContactoId,
    pub oportunidad: Option<OportunidadId>,
    pub creado_por: Option<UsuarioId>,
    pub moneda: String,
    pub items: Vec<ItemNuevo>,
}

/// Arma el pedido con el dominio y lo guarda. Cada producto tiene que existir en la empresa y estar a la venta; un ítem sin
/// precio cobra el de lista. La comparten [`ServicioComandosVentas::hacer_crear_pedido`] y la API para eventos.
pub(super) async fn crear_pedido_validado<A: CargarProductos + CrearPedido>(
    almacen: &A,
    autor: &Autor,
    empresa: EmpresaId,
    datos: PedidoPorCrear,
) -> Result<PedidoVista, ErrorServicioVentas> {
    let moneda = Moneda::desde_texto(&datos.moneda)?;
    let ids: Vec<_> = datos.items.iter().map(|i| i.producto).collect();
    let productos = almacen.cargar(empresa, &ids).await?;
    let mut items = Vec::with_capacity(datos.items.len());
    for pedido in &datos.items {
        let cargado = productos
            .iter()
            .find(|p| p.id == pedido.producto)
            .ok_or(ErrorServicioVentas::NoExiste("el producto"))?;
        if cargado.producto.estado() != EstadoProducto::ALaVenta {
            return Err(ErrorVentas::dato("producto", "no está a la venta").into());
        }
        let precio = match pedido.precio_unitario_centimos {
            Some(centimos) => Monto::nuevo(centimos, moneda)?,
            None => cargado.producto.precio(),
        };
        let descuento = Monto::nuevo(pedido.descuento_centimos, moneda)?;
        items.push(ItemPedido::nuevo(
            pedido.producto.valor(),
            pedido.cantidad,
            precio,
            descuento,
        )?);
    }
    let pedido = Pedido::nuevo(moneda, items)?;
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
        moneda: moneda.como_texto(),
        total_centimos: pedido.total().centimos(),
        estado: pedido.estado().como_texto(),
    })
}

impl<A: AlmacenVentas, E: ConsultaEmpresa, R: Reloj, S: SeparacionDelPedido>
    ServicioComandosVentas<A, E, R, S>
{
    /// Crea el pedido de una persona con [`crear_pedido_validado`]; quien lo creó queda en `creado_por` si es del equipo.
    pub(super) async fn hacer_crear_pedido(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        d: DatosPedido,
    ) -> Result<PedidoVista, ErrorServicioVentas> {
        decidir(&self.empresas, actor, empresa, Permiso::InscripcionesManejar).await?;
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
        decidir(&self.empresas, actor, empresa, Permiso::InscripcionesManejar).await?;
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
        decidir(&self.empresas, actor, empresa, Permiso::InscripcionesManejar).await?;
        let enviado_en = d.enviado.then(|| self.reloj.ahora());
        let cambio = self
            .almacen
            .sobre_pedido(
                &Autor::equipo(actor),
                empresa,
                Objetivo::Pedido(pedido),
                move |c, id| {
                    let total = c.pedido.total();
                    let monto = match d.monto {
                        MontoDelEnlace::Total => total,
                        MontoDelEnlace::Otro(centimos) => Monto::nuevo(centimos, total.moneda())?,
                        MontoDelEnlace::Saldo => {
                            let reembolsos: Vec<_> =
                                c.reembolsos.iter().map(|r| r.reembolso.clone()).collect();
                            let cobro =
                                Cobro::calcular(total, &c.pagos, &reembolsos, Separacion::nueva(100)?, None)?;
                            cobro.saldo()
                        }
                    };
                    let enlace = EnlacePago::nuevo(monto, total, &d.url)?;
                    Ok(Cambio::EnlaceRegistrado {
                        id: EnlacePagoId::desde(id),
                        enlace,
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
