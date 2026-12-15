//! Puertos de salida de la cola: guardar un envío nuevo y llevarlo por sus estados.

use kernel::{EmpresaId, ErrorAlmacen};
use notificaciones_api::Encolado;
use notificaciones_domain::{Decision, Envio, NuevoEnvio, PoliticaReintentos};
use std::future::Future;
use std::time::Duration;

/// Guardar un envío nuevo.
pub trait GuardarEnvio: Send + Sync {
    /// Guarda el envío como `pendiente` en una transacción corta fijada a su empresa. Es idempotente: si ya hay un envío
    /// con esa clave, no guarda otro y dice [`Encolado::YaEstaba`], también si dos pedidos llegan a la vez.
    fn encolar(
        &self,
        empresa: EmpresaId,
        nuevo: &NuevoEnvio,
    ) -> impl Future<Output = Result<Encolado, ErrorAlmacen>> + Send;
}

/// Llevar los envíos de la cola por sus estados. Cada método es una transacción corta: ninguno espera al servidor de
/// correo con la base ocupada (ARCH-06).
pub trait ColaDeEnvios: Send + Sync {
    /// Toma hasta `limite` envíos pendientes cuyo momento ya llegó. Cada uno queda *arrendado*: sube sus intentos y no se
    /// ofrece a otro trabajador hasta pasado `arriendo`, así que dos trabajadores a la vez nunca reciben el mismo. Antes,
    /// pasa a fallido el que ya agotó los intentos de `politica` sin confirmarse (el servicio se cayó en cada intento).
    fn tomar_lote(
        &self,
        limite: u16,
        arriendo: Duration,
        politica: &PoliticaReintentos,
    ) -> impl Future<Output = Result<Vec<Envio>, ErrorAlmacen>> + Send;

    /// Registra lo que pasó con un envío tomado. Solo se aplica si sigue pendiente y con los mismos intentos con que se
    /// tomó: devuelve `false` si otro trabajador ya lo retomó (el resultado tardío no pisa nada).
    fn registrar(
        &self,
        envio: &Envio,
        decision: &Decision,
    ) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;

    /// Devuelve a la cola, sin gastar el intento, un envío tomado que no se llegó a mandar. Con la misma condición que
    /// [`Self::registrar`]; devuelve `false` si otro ya lo retomó.
    fn soltar(&self, envio: &Envio) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
}
