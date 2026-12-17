//! El trabajo que vence las ofertas de la lista de espera sin que nadie lo pida (020-E12): busca en todas las empresas las
//! fechas con una oferta vencida sin atender ([`BuscarOfertasVencidas`]) y, en cada una, ofrece al siguiente mientras haya cupo
//! con [`ComandosDeEspera::vencer_ofertas_como_sistema`] (transacción de su empresa, fecha bloqueada, auditado como sistema). Lo
//! mueve el trabajador supervisado de `apps/api`. Dos servicios a la vez no ofrecen dos veces: la fecha se bloquea al ofrecer.

use super::error::ErrorDeEventos;
use super::espera::ComandosDeEspera;
use crate::ports::outbound::{
    BuscarOfertasVencidas, ConsultaEmpresa, FechaConOfertaVencida, GuardarEspera, LeerEventos,
    LeerMarcasVisibles, LeerProductos, Reloj,
};
use kernel::ErrorAlmacen;
use std::sync::Arc;

/// Cuántas fechas revisa como máximo una pasada (acota el trabajo, ARCH-07).
pub const FECHAS_POR_PASADA: u16 = 100;

/// Lo que hizo una pasada: cuántas fechas revisó, cuántas ofertas hizo y qué fechas fallaron (con su error, para las trazas).
#[derive(Debug, Default)]
pub struct PasadaDeOfertas {
    pub fechas: usize,
    pub ofertas: usize,
    pub fallidas: Vec<(FechaConOfertaVencida, ErrorDeEventos)>,
}

impl PasadaDeOfertas {
    /// `true` si no hizo ninguna oferta: el trabajador descansa hasta la vuelta siguiente.
    pub const fn sin_trabajo(&self) -> bool {
        self.ofertas == 0
    }
}

/// El trabajo de ofertas: el buscador de fechas de todas las empresas y los comandos de espera.
pub struct TrabajoDeOfertas<B, E, M, R, P, L, G> {
    pub buscar: B,
    pub espera: Arc<ComandosDeEspera<E, M, R, P, L, G>>,
}

impl<B, E, M, R, P, L, G> TrabajoDeOfertas<B, E, M, R, P, L, G>
where
    B: BuscarOfertasVencidas,
    E: ConsultaEmpresa,
    M: LeerMarcasVisibles,
    R: Reloj,
    P: LeerProductos,
    L: LeerEventos,
    G: GuardarEspera,
{
    /// Una pasada: hasta [`FECHAS_POR_PASADA`] fechas, cada una por separado. Si la base no responde corta y devuelve el error
    /// (el trabajador espera y reintenta); cualquier otra falla de una fecha (empresa suspendida, un conflicto) queda en
    /// `fallidas` y no frena a las demás.
    pub async fn pasada(&self) -> Result<PasadaDeOfertas, ErrorAlmacen> {
        let ahora = self.espera.entorno.ahora();
        let fechas = self
            .buscar
            .fechas_con_ofertas_vencidas(ahora, FECHAS_POR_PASADA)
            .await?;
        let mut pasada = PasadaDeOfertas {
            fechas: fechas.len(),
            ..PasadaDeOfertas::default()
        };
        for candidata in fechas {
            match self
                .espera
                .vencer_ofertas_como_sistema(candidata.empresa, candidata.fecha)
                .await
            {
                Ok(hechas) => pasada.ofertas += hechas.len(),
                Err(ErrorDeEventos::Almacen(ErrorAlmacen::NoDisponible)) => {
                    return Err(ErrorAlmacen::NoDisponible);
                }
                Err(e) => pasada.fallidas.push((candidata, e)),
            }
        }
        Ok(pasada)
    }
}
