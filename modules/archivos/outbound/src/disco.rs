//! El almacén de bytes en disco local: `<directorio>/<empresa_id>/<huella>`. Implementa [`GuardarBytes`] y [`LeerBytes`];
//! para pasar a S3 o R2 se escribe otro adaptador de los mismos dos puertos. Ninguna parte de la ruta viene de una persona:
//! la empresa es un `Uuid` y la huella un SHA-256 hexadecimal ya validado, así que no puede salir del directorio.

use archivos_application::ports::outbound::{GuardarBytes, LeerBytes};
use archivos_domain::Huella;
use kernel::{EmpresaId, ErrorAlmacen};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use tokio::fs;
use uuid::Uuid;

/// El almacén en una carpeta del disco. El directorio llega por el constructor (lo conecta `apps/api` con su
/// configuración); se crea al primer archivo.
#[derive(Debug, Clone)]
pub struct AlmacenEnDisco {
    directorio: PathBuf,
}

impl AlmacenEnDisco {
    pub fn nuevo(directorio: impl Into<PathBuf>) -> Self {
        Self {
            directorio: directorio.into(),
        }
    }

    /// La carpeta de una empresa: el único lugar donde se escribe para ella.
    fn carpeta(&self, empresa: EmpresaId) -> PathBuf {
        self.directorio.join(empresa.to_string())
    }
}

/// La clave del archivo en el almacén, relativa al directorio. Es lo que se guarda como `ruta` en la base.
fn clave(empresa: EmpresaId, huella: &Huella) -> String {
    format!("{empresa}/{}", huella.como_texto())
}

/// Traduce un error del disco: el detalle va a las trazas y a quien llamó solo le llega el tipo del error.
fn error_disco(e: &std::io::Error) -> ErrorAlmacen {
    tracing::warn!(error = %e, "falla del disco al guardar o leer un archivo");
    ErrorAlmacen::Interno(format!("disco: {}", e.kind()))
}

/// ¿Ya hay un archivo completo con ese tamaño en `destino`? Como se escribe con renombrado atómico, si existe está entero.
async fn ya_esta(destino: &Path, largo: usize) -> bool {
    let largo = u64::try_from(largo).unwrap_or(u64::MAX);
    fs::metadata(destino)
        .await
        .is_ok_and(|m| m.is_file() && m.len() == largo)
}

/// Escribe `bytes` en el archivo temporal, los baja al disco y lo renombra a `destino`. El renombrado es atómico en el
/// mismo directorio: un lector ve el archivo entero o no lo ve.
async fn escribir_y_renombrar(temporal: &Path, destino: &Path, bytes: &[u8]) -> std::io::Result<()> {
    fs::write(temporal, bytes).await?;
    fs::File::open(temporal).await?.sync_all().await?;
    fs::rename(temporal, destino).await
}

impl GuardarBytes for AlmacenEnDisco {
    /// Si el contenido ya está, no escribe. Si no, lo deja con [`escribir_y_renombrar`] en un temporal de la misma carpeta
    /// (nombre con un `Uuid` nuevo, así dos escrituras a la vez no se pisan) y borra el temporal si algo falla.
    /// Devuelve la [`clave`] que `GuardarRegistro` guarda como ruta.
    async fn guardar(
        &self,
        empresa: EmpresaId,
        huella: &Huella,
        bytes: &[u8],
    ) -> Result<String, ErrorAlmacen> {
        let carpeta = self.carpeta(empresa);
        let destino = carpeta.join(huella.como_texto());
        if ya_esta(&destino, bytes.len()).await {
            return Ok(clave(empresa, huella));
        }
        fs::create_dir_all(&carpeta).await.map_err(|e| error_disco(&e))?;
        let temporal = carpeta.join(format!(
            ".{}.{}.tmp",
            huella.como_texto(),
            Uuid::new_v4().simple()
        ));
        if let Err(e) = escribir_y_renombrar(&temporal, &destino, bytes).await {
            let _ = fs::remove_file(&temporal).await;
            return Err(error_disco(&e));
        }
        Ok(clave(empresa, huella))
    }

    /// Borra el archivo con [`AlmacenEnDisco::quitar_archivo`].
    async fn quitar(&self, empresa: EmpresaId, huella: &Huella) -> Result<(), ErrorAlmacen> {
        self.quitar_archivo(empresa, huella).await
    }
}

impl AlmacenEnDisco {
    /// Quita el archivo de la empresa y la huella; que no esté no es un error. Lo usa [`GuardarBytes::quitar`].
    async fn quitar_archivo(&self, empresa: EmpresaId, huella: &Huella) -> Result<(), ErrorAlmacen> {
        match fs::remove_file(self.carpeta(empresa).join(huella.como_texto())).await {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(error_disco(&e)),
        }
    }
}

impl LeerBytes for AlmacenEnDisco {
    /// Lee el archivo de la empresa y la huella; que no exista es `None`, cualquier otra falla del disco es un error.
    async fn leer(&self, empresa: EmpresaId, huella: &Huella) -> Result<Option<Vec<u8>>, ErrorAlmacen> {
        match fs::read(self.carpeta(empresa).join(huella.como_texto())).await {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(error_disco(&e)),
        }
    }
}
