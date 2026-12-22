//! Las devoluciones que esperan que alguien con permiso las apruebe o las rechace (spec 020, aclarado 27). Las guarda ventas y
//! llegan por su API pública, ya filtradas por marca; eventos las sirve, como a las demás vistas de pagos, porque conoce a la
//! persona. Solo lee: pedirlas, aprobarlas y rechazarlas son comandos de ventas.

use super::consultas::ConsultasDeEventos;
use super::error::ErrorDeEventos;
use crate::armar::{codigo_de_moneda, contacto_vista};
use crate::ports::outbound::{ConsultaEmpresa, LeerContactos, LeerDevoluciones, LeerMarcasVisibles, Reloj};
use crate::vista::{DevolucionPorAprobarVista, EventoResumidoVista};
use kernel::{Actor, ContactoId, EmpresaId, Limite, Permiso};
use std::collections::HashMap;

impl<E, M, R, P, L, LI, LE, CT, C, CP> ConsultasDeEventos<E, M, R, P, L, LI, LE, CT, C, CP>
where
    E: ConsultaEmpresa,
    M: LeerMarcasVisibles,
    R: Reloj,
    CT: LeerContactos,
    C: LeerDevoluciones,
{
    /// Con `reembolsos:aprobar`, las devoluciones por aprobar de las marcas que ve la persona, primero la que más espera. Son dos
    /// viajes para todas: las devoluciones (ventas) y quién pagó (contactos).
    pub async fn devoluciones_por_aprobar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        limite: Limite,
    ) -> Result<Vec<DevolucionPorAprobarVista>, ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir(actor, empresa, Permiso::ReembolsosAprobar, false)
            .await?;
        let leidas = self.cobros.por_aprobar(empresa, &marcas, limite).await?;
        if leidas.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<ContactoId> = leidas.iter().map(|d| d.contacto).collect();
        let personas: HashMap<_, _> = self
            .contactos
            .de_ids(empresa, &ids)
            .await?
            .iter()
            .map(|c| (c.id, contacto_vista(c)))
            .collect();
        Ok(leidas
            .into_iter()
            .map(|d| DevolucionPorAprobarVista {
                id: d.id,
                pago: d.pago,
                monto_centavos: d.monto_centavos,
                moneda: codigo_de_moneda(d.moneda),
                motivo: d.motivo,
                solicitado_por: d.solicitado_por,
                solicitado_en: d.solicitado_en,
                contacto: personas.get(&d.contacto).cloned(),
                evento: EventoResumidoVista {
                    producto: d.producto,
                    nombre: d.evento,
                },
            })
            .collect())
    }
}
