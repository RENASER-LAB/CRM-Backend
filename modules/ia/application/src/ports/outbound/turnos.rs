//! Puerto del turno de una conexión: con la suscripción de ChatGPT va una llamada a la vez por cuenta. Lo implementa
//! `TurnosEnMemoria` en `ia-outbound` (un semáforo por conexión, ARCH-07).

use ia_domain::ConexionId;
use std::future::Future;

/// Reparte el turno de cada conexión.
pub trait TurnosDeConexion: Send + Sync {
    /// Lo que se tiene mientras dura el turno; al soltarlo (`drop`) pasa el turno al que sigue.
    type Turno: Send;

    /// Espera hasta que la conexión esté libre y toma su turno. Se puede cancelar: si se abandona la espera, no se retiene
    /// nada. `EjecutorIa` lo toma antes de llamar al proveedor y lo suelta al terminar la llamada.
    fn tomar(&self, conexion: ConexionId) -> impl Future<Output = Self::Turno> + Send;
}
