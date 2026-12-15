//! Puerto de entrada de la cola: lo llama el trabajador de `notificaciones-inbound` cada vez que le toca.

use kernel::ErrorAlmacen;
use std::future::Future;

/// Lo que pasó en una vuelta del trabajador.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResumenLote {
    /// Cuántos envíos se tomaron de la cola.
    pub tomados: usize,
    /// Cuántos aceptó el servidor de correo.
    pub enviados: usize,
    /// Cuántos fallaron por algo pasajero y quedaron para más tarde.
    pub reintentos: usize,
    /// Cuántos no se intentarán más.
    pub fallidos: usize,
    /// Cuántos se devolvieron a la cola sin intentar porque el servicio se estaba apagando.
    pub devueltos: usize,
    /// Si el lote vino lleno: puede haber más esperando, así que conviene volver a pedir sin descansar.
    pub hay_mas: bool,
}

/// Procesa un lote de la cola. Lo implementa [`crate::ServicioCola`].
pub trait ProcesarCola: Send + Sync {
    /// Toma un lote, manda cada correo y registra su resultado. `seguir` se consulta antes de cada correo: si devuelve
    /// `false` (el servicio se apaga), lo que queda del lote se devuelve a la cola sin intentarse. Falla solo si la cola
    /// no responde; un correo que no sale no es un error de la vuelta, es un resultado que se registra.
    fn procesar_lote(
        &self,
        seguir: &(dyn Fn() -> bool + Sync),
    ) -> impl Future<Output = Result<ResumenLote, ErrorAlmacen>> + Send;
}
