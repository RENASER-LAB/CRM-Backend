//! Puerto de entrada de la página de pago (spec 029): lo que hace quien abre su enlace, sin sesión.

use crate::use_cases::ErrorServicioVentas;
use crate::vista::PaginaVista;
use std::future::Future;

/// La captura que sube la persona desde la página.
#[derive(Debug, Clone)]
pub struct CapturaDePagina {
    pub medio: String,
    /// Cuánto dice que pagó; sin él, lo que la página le cobraba. Una persona del equipo lo compara con la imagen.
    pub monto_centimos: Option<i64>,
    /// El número de operación, si lo escribió.
    pub id_externo: Option<String>,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// La página de pago de un enlace. El código hace de llave: uno mal escrito y uno que no existe responden lo mismo.
pub trait PaginaPublica: Send + Sync {
    /// Qué se cobra y cómo se puede pagar ahora.
    fn ver(&self, codigo: &str) -> impl Future<Output = Result<PaginaVista, ErrorServicioVentas>> + Send;
    /// Registra la captura como un pago por revisar y devuelve la página como queda.
    fn subir_captura(
        &self,
        codigo: &str,
        captura: CapturaDePagina,
    ) -> impl Future<Output = Result<PaginaVista, ErrorServicioVentas>> + Send;
}
