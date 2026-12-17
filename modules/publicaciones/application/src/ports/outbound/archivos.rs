//! Puerto de salida para guardar las imágenes que produce el agente en el módulo de archivos. Lo implementa
//! `publicaciones-outbound` con `archivos_api::GuardarArchivo`; lo usa `producir` al entregar cada lámina.

use kernel::{EmpresaId, ErrorAlmacen};
use std::future::Future;
use uuid::Uuid;

/// Por qué no se pudo guardar la imagen.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorGuardarImagen {
    /// El archivo no sirve (tipo no permitido, vacío o demasiado grande): reintentar no lo arregla.
    #[error("la imagen no es válida: {0}")]
    Invalida(String),
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    #[error("la persona que sube la imagen no existe")]
    PersonaNoExiste,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Guardar los bytes de una imagen de una empresa y obtener su id de archivo.
pub trait GuardarImagen: Send + Sync {
    /// Guarda `bytes` como `image/png` (u otro tipo permitido) de `empresa`, a nombre de `subido_por` si se sabe. El mismo
    /// contenido en la misma empresa devuelve el mismo id (idempotente).
    fn guardar(
        &self,
        empresa: EmpresaId,
        bytes: Vec<u8>,
        tipo_mime: &str,
        subido_por: Option<Uuid>,
    ) -> impl Future<Output = Result<Uuid, ErrorGuardarImagen>> + Send;
}
