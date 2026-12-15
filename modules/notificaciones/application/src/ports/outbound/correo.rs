//! Puerto de salida del correo: mandar un envío por SMTP. Lo implementa `lettre` en `notificaciones-outbound`.

use notificaciones_domain::{Envio, FalloEnvio};
use std::future::Future;

/// Mandar un correo.
pub trait EnviarCorreo: Send + Sync {
    /// Manda el envío y espera la respuesta del servidor. `Ok` solo si el servidor lo aceptó. El fallo dice si conviene
    /// reintentar ([`FalloEnvio::Transitorio`]) o no ([`FalloEnvio::Permanente`]), con un motivo corto sin datos
    /// sensibles. Nunca vuelve a texto plano si el modo exige TLS.
    fn enviar(&self, envio: &Envio) -> impl Future<Output = Result<(), FalloEnvio>> + Send;
}
