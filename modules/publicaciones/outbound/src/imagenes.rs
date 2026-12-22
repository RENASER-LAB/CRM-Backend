//! Los bytes de las imágenes de una publicación, por la API pública de archivos (ARCH-04). Las guarda [`crate::ImagenesEnArchivos`].

use archivos_api::{ArchivoId, LeerArchivo};
use kernel::{EmpresaId, ErrorAlmacen};
use publicaciones_application::ports::outbound::{ImagenLeida, LeerImagen};
use uuid::Uuid;

/// Los tipos que se muestran. Otro (un HTML o un ZIP) no sale por esta ruta aunque esté en archivos.
const TIPOS: [&str; 3] = ["image/png", "image/jpeg", "image/webp"];

/// Leer imágenes con el módulo de archivos. Sin carpeta de archivos (`None`), «no disponible».
#[derive(Clone)]
pub struct ImagenesGuardadas<L>(pub Option<L>);

impl<L: LeerArchivo> LeerImagen for ImagenesGuardadas<L> {
    /// Lee con [`LeerArchivo::leer`]; un tipo que no es de imagen es un dato corrupto.
    async fn leer(&self, empresa: EmpresaId, archivo: Uuid) -> Result<Option<ImagenLeida>, ErrorAlmacen> {
        let archivos = self.0.as_ref().ok_or(ErrorAlmacen::NoDisponible)?;
        let Some(c) = archivos.leer(empresa, ArchivoId::desde(archivo)).await? else {
            return Ok(None);
        };
        let mime = TIPOS.into_iter().find(|t| *t == c.tipo_mime).ok_or_else(|| {
            ErrorAlmacen::Interno(format!("el archivo {archivo} de una lámina no es una imagen"))
        })?;
        Ok(Some(ImagenLeida { bytes: c.bytes, mime }))
    }
}
