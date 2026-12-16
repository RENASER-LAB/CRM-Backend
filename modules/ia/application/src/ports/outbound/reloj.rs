//! Puerto de la hora. El dominio y los casos de uso no la leen por su cuenta (ARCH-05): la piden aquí, y las pruebas ponen
//! una hora fija. Lo implementa `RelojDelSistema` en `ia-outbound`.

use time::OffsetDateTime;

/// La hora de ahora.
pub trait Reloj: Send + Sync {
    /// La hora actual (UTC). Los casos de uso `EjecutorIa` y `ServicioColaIa` la piden en cada operación.
    fn ahora(&self) -> OffsetDateTime;
}
