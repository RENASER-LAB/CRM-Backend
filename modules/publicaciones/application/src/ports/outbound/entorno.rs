//! Puertos de salida de lo que el dominio no puede leer solo (ARCH-05): la hora y los ids nuevos. Los usa el arnés del
//! agente (`producir`) para medir el tiempo del trabajo, decidir hasta cuándo espera un cupo y dar id a cada publicación.
//! Los implementa `apps/api` con el reloj del sistema y `Uuid::now_v7` (todo id es UUID v7); las pruebas, con dobles fijos.

use time::OffsetDateTime;
use uuid::Uuid;

/// La hora actual.
pub trait Reloj: Send + Sync {
    /// Ahora, en UTC.
    fn ahora(&self) -> OffsetDateTime;
}

/// Ids nuevos para lo que el arnés crea.
pub trait NuevoId: Send + Sync {
    /// Un id que no se ha usado.
    fn nuevo(&self) -> Uuid;
}

/// Reloj e ids juntos: lo que pide el arnés. Lo cumple todo tipo que tenga los dos puertos.
pub trait Entorno: Reloj + NuevoId {}

impl<T: Reloj + NuevoId> Entorno for T {}
