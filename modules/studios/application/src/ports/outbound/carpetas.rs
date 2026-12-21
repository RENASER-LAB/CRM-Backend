//! Los archivos en el disco: la carpeta de entrada (material), la de salida (videos montados) y la lectura de un video para
//! descargarlo. Lo implementa `studios-outbound`; lo usan registrar material, el procesador y la descarga.

use kernel::{EmpresaId, ErrorAlmacen};
use std::future::Future;
use std::path::PathBuf;
use studios_domain::RutaRelativa;
use uuid::Uuid;

/// Por qué una ruta no sirve.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorRuta {
    /// No existe, no es un archivo o, por un enlace simbólico, queda fuera de la carpeta.
    #[error("el archivo no está en la carpeta de entrada")]
    Fuera,
    /// El archivo existe pero pesa más de lo que se sirve por la API (se descarga entero en memoria): no es un 404, es un
    /// límite que la persona tiene que conocer.
    #[error("el video pesa más de lo que se sirve por la API")]
    DemasiadoGrande,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Las carpetas de Studios.
pub trait Carpetas: Send + Sync {
    /// La ruta real de un material en la carpeta de entrada DE ESA EMPRESA (`<entrada>/<empresa>/`), ya comprobada: existe, es
    /// un archivo y, resueltos los enlaces simbólicos, sigue dentro de ella (041-R4). Un archivo que no existe y uno que es de
    /// otra empresa dan el mismo `Fuera`: no se revela cuál es.
    fn material(
        &self,
        empresa: EmpresaId,
        ruta: &RutaRelativa,
    ) -> impl Future<Output = Result<PathBuf, ErrorRuta>> + Send;

    /// Dónde se monta el intento `intento` de una producción: la ruta real (el archivo aún no existe) y la relativa a la
    /// carpeta de salida, que es la que se guarda.
    fn destino(
        &self,
        empresa: EmpresaId,
        produccion: Uuid,
        intento: u16,
    ) -> impl Future<Output = (PathBuf, String)> + Send;

    /// Lee un video montado por su ruta relativa a la carpeta de salida; `Fuera` si no está dentro de ella.
    fn leer_video(&self, relativa: &str) -> impl Future<Output = Result<Vec<u8>, ErrorRuta>> + Send;
}
