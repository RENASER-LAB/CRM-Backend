//! Puertos de salida del lado de leer: el registro ya armado como vista y los bytes del almacén.

use crate::vista::ArchivoVista;
use archivos_api::ArchivoId;
use archivos_domain::Huella;
use kernel::{EmpresaId, ErrorAlmacen};
use std::future::Future;

/// Leer el registro de un archivo.
pub trait LeerRegistro: Send + Sync {
    /// El archivo de esa empresa, o `None` si no existe en ella (con la seguridad por fila, el de otra empresa tampoco se
    /// ve).
    fn por_id(
        &self,
        empresa: EmpresaId,
        id: ArchivoId,
    ) -> impl Future<Output = Result<Option<ArchivoVista>, ErrorAlmacen>> + Send;
}

/// Leer los bytes del almacén.
pub trait LeerBytes: Send + Sync {
    /// Los bytes guardados bajo la empresa y la huella, o `None` si el almacén no los tiene.
    fn leer(
        &self,
        empresa: EmpresaId,
        huella: &Huella,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, ErrorAlmacen>> + Send;
}
