//! Puerto del trabajo que vence las ofertas de la lista de espera (020-E12): encontrar, en todas las empresas, las fechas que
//! tienen una oferta vencida sin atender. Es lo único que ve más de una empresa; el cambio de cada fecha va después por
//! [`crate::GuardarEspera::ofrecer_siguiente`], con la transacción de su empresa.

use eventos_api::FechaEventoId;
use kernel::{EmpresaId, ErrorAlmacen};
use std::future::Future;
use time::OffsetDateTime;

/// Una fecha con una oferta vencida que todavía nadie atendió, y su empresa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FechaConOfertaVencida {
    pub empresa: EmpresaId,
    pub fecha: FechaEventoId,
}

/// Buscar las fechas con ofertas vencidas sin atender (lado de los comandos: lo usa solo el trabajo de ofertas).
pub trait BuscarOfertasVencidas: Send + Sync {
    /// Hasta `tope` fechas donde alguna oferta venció a `ahora` o antes y, desde que venció, no se hizo otra oferta en esa
    /// fecha. Primero las que vencieron hace menos. No dice si hay cupo: eso lo decide `ofrecer_siguiente` con la fecha
    /// bloqueada.
    fn fechas_con_ofertas_vencidas(
        &self,
        ahora: OffsetDateTime,
        tope: u16,
    ) -> impl Future<Output = Result<Vec<FechaConOfertaVencida>, ErrorAlmacen>> + Send;
}
