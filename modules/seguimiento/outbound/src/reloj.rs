//! La hora del sistema para los casos de uso (ARCH-05): el único lugar de seguimiento que lee el reloj.

use seguimiento_application::ports::outbound::Reloj;
use time::OffsetDateTime;

/// El reloj de producción: la hora actual en UTC. `apps/api` se lo pasa a los dos servicios.
#[derive(Debug, Clone, Copy, Default)]
pub struct RelojDelSistema;

impl Reloj for RelojDelSistema {
    /// La hora del sistema ahora mismo.
    fn ahora(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }
}
