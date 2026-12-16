//! La fila de un archivo y su paso a la entidad del dominio, para el lado de escribir.

use archivos_domain::{Archivo, ArchivoId, DatosArchivo};
use kernel::{EmpresaId, ErrorAlmacen};
use sqlx::FromRow;
use uuid::Uuid;

/// Un archivo tal como está en `archivos.archivos`.
#[derive(FromRow)]
pub(crate) struct FilaArchivo {
    id: Uuid,
    empresa_id: Uuid,
    ruta: String,
    tipo_mime: String,
    bytes: i64,
    huella: String,
    subido_por: Option<Uuid>,
}

impl FilaArchivo {
    /// Vuelve a validar lo que viene de la base y arma la entidad. Un dato roto es un error interno que dice el id y el
    /// campo, nunca el contenido.
    pub(crate) fn a_archivo(self) -> Result<Archivo, ErrorAlmacen> {
        Archivo::cargar(
            ArchivoId::desde(self.id),
            EmpresaId::desde(self.empresa_id),
            &DatosArchivo {
                ruta: &self.ruta,
                tipo_mime: &self.tipo_mime,
                bytes: self.bytes,
                huella: &self.huella,
                subido_por: self.subido_por,
            },
        )
        .map_err(|e| ErrorAlmacen::Interno(format!("archivo {} con un dato roto en {}", self.id, e.campo)))
    }
}
