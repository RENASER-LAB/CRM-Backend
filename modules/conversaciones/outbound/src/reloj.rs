//! La hora de verdad, para los casos de uso que reciben [`Reloj`] (el dominio no la toma por su cuenta, ARCH-05).

use conversaciones_application::ports::outbound::Reloj;
use time::OffsetDateTime;

/// El reloj del sistema.
#[derive(Debug, Clone, Copy, Default)]
pub struct RelojDelSistema;

impl Reloj for RelojDelSistema {
    /// La hora de ahora en UTC, con `OffsetDateTime::now_utc`.
    fn ahora(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }
}
