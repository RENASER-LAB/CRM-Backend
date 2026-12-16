//! Puerto de salida de los interesados (spec 022-R9): encolar el mensaje de interés que sale por el número de WhatsApp de la
//! marca. Tiene la misma forma que `conversaciones_api::EncolarPlantilla` (spec de canales, rama `feature/canales-api`), que lo
//! implementará un adaptador cuando llegue a `main`; mientras tanto las pruebas usan un doble. Ojo: encolar **no es idempotente**,
//! así que quien lo use debe guardar el [`MensajeId`] antes de reintentar (por eso los interesados necesitan su tabla de mensajes,
//! pregunta abierta de la spec).

use kernel::{EmpresaId, ErrorAlmacen, MarcaId, MensajeId};
use std::future::Future;

/// Por qué no se pudo encolar el mensaje.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorEncolarInteres {
    #[error("la empresa no existe o está suspendida")]
    EmpresaNoDisponible,
    /// La marca no tiene un número de WhatsApp conectado.
    #[error("la marca no tiene un número de WhatsApp conectado")]
    SinNumero,
    /// El número de la marca no tiene la plantilla aprobada.
    #[error("la plantilla no está disponible en el número de la marca")]
    PlantillaNoDisponible,
    #[error("el teléfono no es un número internacional válido")]
    TelefonoInvalido,
    #[error("variables inválidas: {0}")]
    VariablesInvalidas(String),
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Encolar un mensaje de interés (una plantilla de marketing) para un teléfono, por el número de la marca.
pub trait EncolarInteres: Send + Sync {
    /// Deja en la cola de salida un mensaje del sistema con la plantilla `plantilla` y sus `variables` para ese `telefono` (E.164),
    /// y devuelve su id. Llamarla dos veces deja dos mensajes.
    fn encolar(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        telefono: &str,
        plantilla: &str,
        variables: Vec<String>,
    ) -> impl Future<Output = Result<MensajeId, ErrorEncolarInteres>> + Send;
}
