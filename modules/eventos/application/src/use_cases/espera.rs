//! Comandos de la lista de espera: anotar a alguien al final de la cola, ofrecerle el cupo a quien toca y vencer las ofertas
//! (ofrecer a los siguientes mientras haya cupo libre). El permiso es `inscripciones:manejar`. El orden de la cola y las 12
//! horas son del dominio (`ofrecer_cupo`), que aplica el adaptador dentro de su transacción con la fecha bloqueada.

use super::acceso::{Entorno, producto_visible};
use super::error::ErrorDeEventos;
use crate::ports::outbound::{
    ConsultaEmpresa, GuardarEspera, LeerEventos, LeerMarcasVisibles, LeerProductos, OfertaHecha, Reloj,
};
use eventos_api::{EsperaId, FechaEventoId};
use kernel::{Actor, Autor, ContactoId, EmpresaId, MarcasVisibles, Permiso};

/// Cuántas ofertas se hacen como máximo en una pasada de «vencer ofertas» (acota el trabajo, ARCH-07).
pub const MAX_OFERTAS_POR_PASADA: usize = 50;

/// Los comandos de la lista de espera.
pub struct ComandosDeEspera<E, M, R, P, L, G> {
    pub entorno: Entorno<E, M, R>,
    pub productos: P,
    pub eventos: L,
    pub guardar: G,
}

impl<E, M, R, P, L, G> ComandosDeEspera<E, M, R, P, L, G>
where
    E: ConsultaEmpresa,
    M: LeerMarcasVisibles,
    R: Reloj,
    P: LeerProductos,
    L: LeerEventos,
    G: GuardarEspera,
{
    /// Comprueba que la fecha existe y que su evento es de una marca visible.
    async fn fecha_visible(
        &self,
        marcas: &MarcasVisibles,
        empresa: EmpresaId,
        fecha: FechaEventoId,
    ) -> Result<(), ErrorDeEventos> {
        let f = self
            .eventos
            .fecha(empresa, fecha)
            .await?
            .ok_or(ErrorDeEventos::NoExiste)?;
        producto_visible(&self.productos, marcas, empresa, f.producto)
            .await
            .map(|_| ())
    }

    /// Anota a un contacto al final de la cola de una fecha (su `desde` es ahora). Si ya estaba, `YaEnEspera`.
    pub async fn anotar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        fecha: FechaEventoId,
        contacto: ContactoId,
    ) -> Result<EsperaId, ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir(actor, empresa, Permiso::InscripcionesManejar, true)
            .await?;
        self.fecha_visible(&marcas, empresa, fecha).await?;
        let desde = self.entorno.ahora();
        Ok(self
            .guardar
            .anotar(empresa, &Autor::equipo(actor), fecha, contacto, desde)
            .await?)
    }

    /// Ofrece el cupo a quien toca por 12 horas. `None` si no hay cupo libre o nadie a quien ofrecer.
    pub async fn ofrecer_siguiente(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        fecha: FechaEventoId,
    ) -> Result<Option<OfertaHecha>, ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir(actor, empresa, Permiso::InscripcionesManejar, true)
            .await?;
        self.fecha_visible(&marcas, empresa, fecha).await?;
        let ahora = self.entorno.ahora();
        Ok(self
            .guardar
            .ofrecer_siguiente(empresa, &Autor::equipo(actor), fecha, ahora)
            .await?)
    }

    /// Vence las ofertas: las vencidas ya no reservan cupo y esas personas vuelven al final de la cola, así que se ofrece a los
    /// que siguen mientras quede cupo libre (hasta [`MAX_OFERTAS_POR_PASADA`]). Devuelve las ofertas que hizo.
    pub async fn vencer_ofertas(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        fecha: FechaEventoId,
    ) -> Result<Vec<OfertaHecha>, ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir(actor, empresa, Permiso::InscripcionesManejar, true)
            .await?;
        self.fecha_visible(&marcas, empresa, fecha).await?;
        let autor = Autor::equipo(actor);
        let mut hechas = Vec::new();
        while hechas.len() < MAX_OFERTAS_POR_PASADA {
            let ahora = self.entorno.ahora();
            match self
                .guardar
                .ofrecer_siguiente(empresa, &autor, fecha, ahora)
                .await?
            {
                Some(oferta) => hechas.push(oferta),
                None => break,
            }
        }
        Ok(hechas)
    }
}
