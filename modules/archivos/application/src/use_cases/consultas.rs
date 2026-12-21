//! La consulta de archivos: leer. Busca el registro con el puerto de lectura y trae los bytes del almacén. No usa puertos
//! ni tipos del lado de guardar (lo vigila `architecture-tests` si el módulo se suma a su lista de CQRS).

use crate::ports::outbound::{LeerBytes, LeerRegistro};
use archivos_api::{ArchivoId, ContenidoArchivo, LeerArchivo};
use kernel::{EmpresaId, ErrorAlmacen};

/// Las consultas, genéricas sobre el registro y el almacén de bytes (DIP).
pub struct ServicioConsultasArchivos<R, B> {
    registros: R,
    almacen: B,
}

impl<R: LeerRegistro, B: LeerBytes> ServicioConsultasArchivos<R, B> {
    pub fn nuevo(registros: R, almacen: B) -> Self {
        Self { registros, almacen }
    }
}

impl<R: LeerRegistro, B: LeerBytes> LeerArchivo for ServicioConsultasArchivos<R, B> {
    /// Busca el registro con [`LeerRegistro::por_id`] (solo ve los de la empresa) y, si existe, sus bytes con
    /// [`LeerBytes::leer`]. Un registro sin bytes en el almacén es un error interno: nunca debería pasar, porque los
    /// bytes se guardan antes que el registro.
    async fn leer(
        &self,
        empresa: EmpresaId,
        id: ArchivoId,
    ) -> Result<Option<ContenidoArchivo>, ErrorAlmacen> {
        Ok(self
            .leer_con_huella(empresa, id)
            .await?
            .map(|(contenido, _)| contenido))
    }

    /// Recupera la huella del registro que identifica los bytes en el almacén de esta empresa.
    async fn leer_con_huella(
        &self,
        empresa: EmpresaId,
        id: ArchivoId,
    ) -> Result<Option<(ContenidoArchivo, String)>, ErrorAlmacen> {
        let Some(vista) = self.registros.por_id(empresa, id).await? else {
            return Ok(None);
        };
        let bytes = self.almacen.leer(empresa, &vista.huella).await?.ok_or_else(|| {
            ErrorAlmacen::Interno(format!("el archivo {id} no tiene sus bytes en el almacén"))
        })?;
        Ok(Some((
            ContenidoArchivo {
                bytes,
                tipo_mime: vista.tipo.como_texto().to_owned(),
            },
            vista.huella.como_texto().to_owned(),
        )))
    }
}
