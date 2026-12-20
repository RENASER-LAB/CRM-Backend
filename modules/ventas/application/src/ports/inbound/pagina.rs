//! Puertos de entrada de la página de pago (spec 029): lo que hace quien abre su enlace, sin sesión. El código hace de llave: uno mal
//! escrito y uno que no existe responden lo mismo.

use crate::use_cases::ErrorServicioVentas;
use crate::vista::PaginaVista;
use std::future::Future;

/// La captura que sube la persona desde la página. No pide el número de operación: ya se lee en la imagen, y aceptarlo de un
/// anónimo le dejaría averiguar u ocupar los números de la empresa.
#[derive(Debug, Clone)]
pub struct CapturaDePagina {
    pub medio: String,
    /// Cuánto dice que pagó; sin él, lo que la página le cobraba. Una persona del equipo lo compara con la imagen.
    pub monto_centimos: Option<i64>,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// Ver la página de pago de un enlace.
pub trait PaginaPublica: Send + Sync {
    /// Qué se cobra y cómo se puede pagar ahora.
    fn ver(&self, codigo: &str) -> impl Future<Output = Result<PaginaVista, ErrorServicioVentas>> + Send;
}

/// Recibir la captura de quien pagó por su cuenta.
pub trait CapturaPublica: Send + Sync {
    /// Registra la captura como un pago por revisar.
    fn subir_captura(
        &self,
        codigo: &str,
        captura: CapturaDePagina,
    ) -> impl Future<Output = Result<(), ErrorServicioVentas>> + Send;
}
