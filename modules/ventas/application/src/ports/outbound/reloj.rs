//! Puerto de salida de los comandos: la hora. El dominio no la lee (ARCH-05): los casos de uso la piden aquí y se la pasan como
//! dato, y una prueba la fija.

use time::OffsetDateTime;

/// La hora actual. En producción es la del sistema; en las pruebas, una fija.
pub trait Reloj: Send + Sync {
    /// La hora de ahora; los casos de uso se la pasan al dominio como dato.
    fn ahora(&self) -> OffsetDateTime;
}
