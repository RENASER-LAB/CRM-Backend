//! Puertos para mostrar la imagen de una lámina: qué archivo tiene y sus bytes. Son de lectura; guardarla es de [`super::archivos`].

use super::PublicacionId;
use kernel::{EmpresaId, ErrorAlmacen, MarcasVisibles};
use std::future::Future;
use uuid::Uuid;

/// Los bytes de una imagen y su tipo, que es uno de los que se pueden mostrar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImagenLeida {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
}

/// Qué archivo tiene una lámina.
pub trait LeerArchivoDeLamina: Send + Sync {
    /// El archivo de esa lámina, o `None` si la publicación no existe, es de otra empresa o de una marca que no se ve, si no tiene esa
    /// lámina, o si su imagen todavía no está. Un solo viaje.
    fn archivo_de_lamina(
        &self,
        empresa: EmpresaId,
        publicacion: PublicacionId,
        orden: u16,
        marcas: &MarcasVisibles,
    ) -> impl Future<Output = Result<Option<Uuid>, ErrorAlmacen>> + Send;
}

/// Leer los bytes de una imagen guardada.
pub trait LeerImagen: Send + Sync {
    /// La imagen, o `None` si no está en esa empresa.
    fn leer(
        &self,
        empresa: EmpresaId,
        archivo: Uuid,
    ) -> impl Future<Output = Result<Option<ImagenLeida>, ErrorAlmacen>> + Send;
}
