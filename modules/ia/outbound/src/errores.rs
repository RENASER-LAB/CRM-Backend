//! Traducción de los fallos de Rig y de la sesión de ChatGPT a [`ErrorProveedor`], y los errores de armado de los
//! adaptadores. Ningún error lleva el texto del proveedor, una dirección ni un secreto: solo la clase del fallo.
//! Lo usa el adaptador de texto ([`crate::rig_texto`]); el puente de imagen ([`crate::puente`]) traduce a mano porque
//! habla su propio contrato.

use ia_application::ErrorProveedor;
use rig_core::ProviderError;
use rig_core::providers::auth::AuthError;
use time::{Duration, OffsetDateTime};

/// Lo que puede fallar al armar un adaptador (antes de la primera llamada).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorArmado {
    /// Esta compilación de Rig no trae el cliente HTTP compartido (falta la feature `reqwest`).
    #[error("Rig no trae un cliente HTTP en esta compilación")]
    SinClienteHttp,
    /// El token del puente está vacío.
    #[error("el token del puente de IA está vacío")]
    TokenVacio,
    /// La dirección base del puente no es una URL http o https.
    #[error("la dirección del puente de IA no es válida")]
    DireccionInvalida,
    /// No se pudo crear el cliente HTTP del puente.
    #[error("no se pudo crear el cliente HTTP del puente de IA")]
    ClienteHttp,
}

/// Códigos de error de OpenAI que significan «se acabó el cupo» (`provider_response.rs:287-293`, la lista de códigos
/// finales de Rig: ni reintentar sirve hasta que se renueve o se pague).
const CODIGOS_DE_CUPO: [&str; 3] = [
    "insufficient_quota",
    "quota_exceeded",
    "billing_hard_limit_reached",
];

/// Tope de la espera que se acepta de `Retry-After`: más que esto se considera un dato absurdo y se ignora.
const ESPERA_MAXIMA_SEGUNDOS: i64 = 30 * 24 * 3600;

/// Clasifica un fallo de una llamada de Rig. 401/403 y credencial rechazada son sesión vencida; un código de cupo o un 429
/// son sin cupo (con la hora de vuelta si `Retry-After` la trae en segundos); una respuesta que se quedó muda es tiempo;
/// lo demás es del proveedor. `ahora` entra por parámetro para que la prueba no dependa del reloj. Lo llama
/// [`crate::rig_texto::RigTexto`].
pub(crate) fn desde_rig(error: &ProviderError, ahora: OffsetDateTime) -> ErrorProveedor {
    if matches!(error, ProviderError::InvalidAuthentication(_)) {
        return ErrorProveedor::SesionVencida;
    }
    if matches!(error, ProviderError::Stalled(_)) {
        return ErrorProveedor::Tiempo;
    }
    let respuesta = error.provider_response();
    let es_de_cupo = respuesta
        .and_then(|r| r.machine_code())
        .is_some_and(|codigo| CODIGOS_DE_CUPO.contains(&codigo.as_str()));
    let estado = error.provider_response_status().map(|e| e.as_u16());
    if es_de_cupo || estado == Some(429) {
        let vuelve_en = respuesta
            .and_then(|r| r.headers.as_ref())
            .and_then(|cabeceras| cabeceras.get("retry-after"))
            .and_then(|valor| valor.to_str().ok())
            .and_then(|texto| texto.trim().parse::<i64>().ok())
            .and_then(|segundos| hora_de_vuelta(ahora, segundos));
        return ErrorProveedor::SinCupo { vuelve_en };
    }
    if matches!(estado, Some(401 | 403)) {
        return ErrorProveedor::SesionVencida;
    }
    ErrorProveedor::Proveedor
}

/// `ahora` más `segundos`, si es una espera razonable (de 0 a 30 días); si no, `None`.
pub(crate) fn hora_de_vuelta(ahora: OffsetDateTime, segundos: i64) -> Option<OffsetDateTime> {
    if !(0..=ESPERA_MAXIMA_SEGUNDOS).contains(&segundos) {
        return None;
    }
    ahora.checked_add(Duration::seconds(segundos))
}

/// Clasifica un fallo de la sesión de ChatGPT al pedir el token. Que no haya sesión, que no se pueda refrescar o que el
/// registro guardado esté roto es sesión vencida (la reconecta una persona); un fallo de red o de disco es del
/// proveedor. Lo llama [`crate::rig_texto::SesionesChatgpt`].
pub(crate) fn desde_autenticacion(error: &AuthError) -> ErrorProveedor {
    match error {
        AuthError::Message(_) | AuthError::Json(_) => ErrorProveedor::SesionVencida,
        AuthError::Io(_) | AuthError::Http(_) | AuthError::Reply { .. } | AuthError::Store(_) => {
            ErrorProveedor::Proveedor
        }
    }
}
