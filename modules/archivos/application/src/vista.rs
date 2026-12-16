//! Lo que se lee de un archivo guardado, ya armado como vista (CQRS): sin pasar por la entidad del dominio.

use archivos_api::ArchivoId;
use archivos_domain::{Huella, TipoMime};

/// Un archivo guardado, con lo justo para devolver su contenido: su tipo y la huella con que se busca en el almacén.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivoVista {
    pub id: ArchivoId,
    pub tipo: TipoMime,
    pub huella: Huella,
    pub bytes: u64,
}
