//! La hora real para el servicio: implementa el puerto `Reloj`. Las pruebas ponen una hora fija en su lugar (ARCH-05).

use ia_application::Reloj;
use time::OffsetDateTime;

/// El reloj del sistema (UTC).
#[derive(Debug, Clone, Copy, Default)]
pub struct RelojDelSistema;

impl Reloj for RelojDelSistema {
    /// La hora actual. Lo usan `EjecutorIa` y `ServicioColaIa`.
    fn ahora(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }
}
