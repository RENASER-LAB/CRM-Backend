//! Los errores de los casos de uso de documentos. El adaptador HTTP los traduce a su código; ninguno lleva texto del
//! documento, del proveedor ni secretos.

use ia_domain::{CambioNoPermitido, ErrorDocumento, EstadoDocumento};
use kernel::ErrorAlmacen;

/// Un campo que no se acepta, con su nombre en la API y el motivo en español.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatoInvalido {
    pub campo: &'static str,
    pub motivo: String,
}

/// Por qué no se pudo hacer lo pedido con un documento.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorDocumentos {
    #[error("dato inválido en {}", .0.campo)]
    DatoInvalido(DatoInvalido),
    /// El texto pasa de 1 MiB (413).
    #[error("el documento es demasiado grande")]
    DemasiadoGrande,
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    #[error("la empresa está suspendida")]
    EmpresaSuspendida,
    #[error("el documento no existe en la empresa")]
    NoExiste,
    #[error("sin permiso")]
    SinPermiso,
    /// La empresa ya tiene el máximo de documentos.
    #[error("la empresa llegó al tope de documentos")]
    TopeDeDocumentos,
    /// El documento no admite ese cambio desde su estado.
    #[error("el documento está {}", .0.como_texto())]
    EstadoNoPermite(EstadoDocumento),
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

impl ErrorDocumentos {
    /// Un dato inválido del campo `campo`.
    pub(crate) fn dato(campo: &'static str, motivo: impl Into<String>) -> Self {
        Self::DatoInvalido(DatoInvalido {
            campo,
            motivo: motivo.into(),
        })
    }
}

impl From<ErrorDocumento> for ErrorDocumentos {
    /// Cada error del dominio con el campo de la API que falla; el texto de más de 1 MiB es 413.
    fn from(e: ErrorDocumento) -> Self {
        let campo = match e {
            ErrorDocumento::TextoMuyGrande => return Self::DemasiadoGrande,
            ErrorDocumento::Titulo => "titulo",
            ErrorDocumento::Origen => "origen",
            ErrorDocumento::Tema => "tema",
            ErrorDocumento::Texto(_) | ErrorDocumento::DemasiadosFragmentos => "texto",
            ErrorDocumento::DemasiadosRoles => "roles",
        };
        Self::dato(campo, e.to_string())
    }
}

impl From<CambioNoPermitido> for ErrorDocumentos {
    /// El cambio de estado que el dominio no permite.
    fn from(e: CambioNoPermitido) -> Self {
        Self::EstadoNoPermite(e.0)
    }
}
