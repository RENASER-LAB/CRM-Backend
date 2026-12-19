//! Registrar un pago con la imagen de su captura: todo o nada. Primero se comprueba el permiso, el pedido y la imagen (su tipo real,
//! su tamaño); solo entonces se guarda el archivo y, con su id, el pago. Si el pago no se guarda, la captura se descarta.

use super::acceso::{decidir, persona_del_equipo};
use super::comandos::ServicioComandosVentas;
use super::error::ErrorServicioVentas;
use crate::ports::inbound::{DatosPago, DatosPagoConCaptura};
use crate::ports::outbound::{
    AlmacenDeCapturas, AlmacenVentas, ConsultaEmpresa, LeerMarcasVisibles, Objetivo, Reloj,
    SeparacionDelPedido,
};
use crate::vista::PagoVista;
use kernel::{Actor, EmpresaId, Permiso};
use ventas_api::PedidoId;
use ventas_domain::{Captura, ErrorVentas, Via};

impl<A, E, R, S, V, K> ServicioComandosVentas<A, E, R, S, V, K>
where
    A: AlmacenVentas,
    E: ConsultaEmpresa,
    R: Reloj,
    S: SeparacionDelPedido,
    V: LeerMarcasVisibles,
    K: AlmacenDeCapturas,
{
    /// Valida lo que no necesita la base (vía, monto y [`Captura::nueva`]), guarda la imagen con el almacén de capturas y registra
    /// el pago con [`Self::guardar_pago`], citando el archivo como comprobante. El permiso y el pedido se comprueban aquí,
    /// antes de guardar los bytes, para no dejar archivos por un pedido ajeno.
    pub(super) async fn hacer_registrar_pago_con_captura(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        pedido: PedidoId,
        d: DatosPagoConCaptura,
    ) -> Result<PagoVista, ErrorServicioVentas> {
        decidir(&self.empresas, actor, empresa, Permiso::PagosValidar, true).await?;
        self.exigir_objetivo(actor, empresa, Objetivo::Pedido(pedido), "el pedido")
            .await?;
        if Via::desde_texto(&d.via)?.es_pasarela() {
            return Err(ErrorVentas::dato("via", "las pasarelas registran sus pagos solas").into());
        }
        if d.monto_centimos <= 0 {
            return Err(ErrorVentas::dato("monto", "debe ser mayor que 0").into());
        }
        let captura = Captura::nueva(&d.content_type, d.bytes)?;
        let archivo = self
            .capturas
            .guardar(empresa, &captura, persona_del_equipo(actor, empresa))
            .await?;
        let datos = DatosPago {
            via: d.via,
            monto_centimos: d.monto_centimos,
            id_externo: d.id_externo,
            comprobante_id: Some(archivo),
            enlace_pago_id: None,
        };
        match self.guardar_pago(actor, empresa, pedido, datos).await {
            Ok(pago) => Ok(pago),
            Err(e) => {
                // Si descartar también falla, el error que importa es el del pago; el adaptador deja su traza.
                let _ = self.capturas.descartar(empresa, archivo).await;
                Err(e)
            }
        }
    }
}
