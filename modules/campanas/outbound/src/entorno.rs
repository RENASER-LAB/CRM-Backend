//! La hora del sistema y el azar del código público (ARCH-05: el dominio los recibe como datos).

use campanas_application::Entorno;
use time::OffsetDateTime;
use uuid::Uuid;

/// El reloj y el generador aleatorio del sistema operativo.
#[derive(Clone, Copy, Default)]
pub struct EntornoDelSistema;

impl Entorno for EntornoDelSistema {
    fn ahora(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    /// 5 bytes de un `Uuid::new_v4` (el azar del sistema operativo, vía `getrandom`): el código público no es un id y no debe
    /// llevar la hora, como pasaría con un v7.
    fn azar_de_codigo(&self) -> [u8; 5] {
        let b = Uuid::new_v4().into_bytes();
        [b[0], b[1], b[2], b[3], b[4]]
    }
}
