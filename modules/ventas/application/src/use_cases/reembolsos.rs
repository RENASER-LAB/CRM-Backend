//! Los comandos de reembolsos: pedirlo (`reembolsos:registrar`), aprobarlo o rechazarlo (`reembolsos:aprobar`). Todos toman el
//! pedido con `FOR UPDATE`, así dos reembolsos a la vez de un mismo pago se turnan y la suma nunca pasa del pago.

use super::acceso::{decidir, persona_del_equipo};
use super::comandos::ServicioComandosVentas;
use super::error::ErrorServicioVentas;
use crate::ports::inbound::DatosReembolso;
use crate::ports::outbound::{
    AlmacenDeCapturas, AlmacenVentas, Cambio, ConsultaEmpresa, LeerMarcasVisibles, Objetivo, Reloj,
    SeparacionDelPedido,
};
use crate::vista::ReembolsoVista;
use kernel::{Actor, Autor, EmpresaId, Permiso};
use ventas_api::{PagoId, ReembolsoId};
use ventas_domain::{ErrorVentas, Monto, Reembolso};

/// Copia el reembolso a texto plano.
fn vista(id: ReembolsoId, r: &Reembolso) -> ReembolsoVista {
    ReembolsoVista {
        id,
        pago_id: PagoId::desde(r.pago()),
        monto_centimos: r.monto().centimos(),
        aprobado: r.aprobado().is_some(),
        rechazado: r.rechazado().is_some(),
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
    /// Registra la devolución con [`Reembolso::solicitar`], contando los reembolsos que el pago ya tiene (aprobados o no; los
    /// rechazados no, su monto quedó libre).
    pub(super) async fn hacer_registrar_reembolso(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        pago: PagoId,
        d: DatosReembolso,
    ) -> Result<ReembolsoVista, ErrorServicioVentas> {
        decidir(&self.empresas, actor, empresa, Permiso::ReembolsosRegistrar, true).await?;
        self.exigir_objetivo(actor, empresa, Objetivo::Pago(pago), "el pago")
            .await?;
        let solicitante = persona_del_equipo(actor, empresa).ok_or(ErrorServicioVentas::SinPersona)?;
        let cambio = self
            .almacen
            .sobre_pedido(
                &Autor::equipo(actor),
                empresa,
                Objetivo::Pago(pago),
                move |c, id| {
                    let pagado = c
                        .pagos
                        .iter()
                        .find(|p| p.id() == pago.valor())
                        .ok_or(ErrorVentas::dato("pago", "no es de este pedido"))?;
                    let anteriores: Vec<Monto> = c
                        .reembolsos
                        .iter()
                        .filter(|r| r.reembolso.pago() == pago.valor() && r.reembolso.vigente())
                        .map(|r| r.reembolso.monto())
                        .collect();
                    let monto = Monto::nuevo(d.monto_centimos, pagado.monto().moneda())?;
                    let reembolso = Reembolso::solicitar(pagado, &anteriores, monto, &d.motivo, solicitante)?;
                    Ok(Cambio::ReembolsoRegistrado {
                        id: ReembolsoId::desde(id),
                        reembolso,
                    })
                },
            )
            .await?;
        match cambio {
            Cambio::ReembolsoRegistrado { id, reembolso } => Ok(vista(id, &reembolso)),
            _ => Err(ErrorServicioVentas::NoExiste("el reembolso")),
        }
    }

    /// Aprueba la devolución con [`Reembolso::aprobar`]: una sola vez y nunca por quien la pidió. Ver [`Self::resolver_reembolso`].
    pub(super) async fn hacer_aprobar_reembolso(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        reembolso: ReembolsoId,
    ) -> Result<ReembolsoVista, ErrorServicioVentas> {
        let ahora = self.reloj.ahora();
        self.resolver_reembolso(actor, empresa, reembolso, move |mut r, por| {
            r.aprobar(por, ahora)?;
            Ok(Cambio::ReembolsoAprobado {
                id: reembolso,
                reembolso: r,
            })
        })
        .await
    }

    /// Rechaza la devolución con [`Reembolso::rechazar`] y su motivo: solo pendiente y nunca por quien la pidió; su monto queda
    /// libre (aclarado 24). Ver [`Self::resolver_reembolso`].
    pub(super) async fn hacer_rechazar_reembolso(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        reembolso: ReembolsoId,
        motivo: String,
    ) -> Result<ReembolsoVista, ErrorServicioVentas> {
        let ahora = self.reloj.ahora();
        self.resolver_reembolso(actor, empresa, reembolso, move |mut r, por| {
            r.rechazar(por, ahora, &motivo)?;
            Ok(Cambio::ReembolsoRechazado {
                id: reembolso,
                reembolso: r,
            })
        })
        .await
    }

    /// Lo que comparten aprobar y rechazar: exige `reembolsos:aprobar`, que el reembolso sea visible y que quien decide sea del
    /// equipo; luego, con el pedido bloqueado, carga el reembolso y le aplica `resolver` (que pasa por el dominio).
    async fn resolver_reembolso<F>(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        reembolso: ReembolsoId,
        resolver: F,
    ) -> Result<ReembolsoVista, ErrorServicioVentas>
    where
        F: FnOnce(Reembolso, kernel::UsuarioId) -> Result<Cambio, ErrorVentas> + Send,
    {
        decidir(&self.empresas, actor, empresa, Permiso::ReembolsosAprobar, true).await?;
        self.exigir_objetivo(actor, empresa, Objetivo::Reembolso(reembolso), "el reembolso")
            .await?;
        let quien = persona_del_equipo(actor, empresa).ok_or(ErrorServicioVentas::SinPersona)?;
        let cambio = self
            .almacen
            .sobre_pedido(
                &Autor::equipo(actor),
                empresa,
                Objetivo::Reembolso(reembolso),
                move |c, _| {
                    let r = c
                        .reembolsos
                        .iter()
                        .find(|r| r.id == reembolso)
                        .ok_or(ErrorVentas::dato("reembolso", "no es de este pedido"))?
                        .reembolso
                        .clone();
                    resolver(r, quien)
                },
            )
            .await?;
        match cambio {
            Cambio::ReembolsoAprobado { id, reembolso } | Cambio::ReembolsoRechazado { id, reembolso } => {
                Ok(vista(id, &reembolso))
            }
            _ => Err(ErrorServicioVentas::NoExiste("el reembolso")),
        }
    }
}
