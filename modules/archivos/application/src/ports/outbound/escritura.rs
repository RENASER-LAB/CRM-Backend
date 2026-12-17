//! Puertos de salida del lado de escribir: la huella del contenido, el registro en la base y los bytes en el almacén.

use archivos_domain::{Archivo, Huella, NuevoArchivo};
use kernel::{EmpresaId, ErrorAlmacen};
use std::future::Future;

/// Por qué no se pudo guardar el registro.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorGuardar {
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    /// `subido_por` no es una persona que exista (issue #46).
    #[error("la persona que sube el archivo no existe")]
    PersonaNoExiste,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// El registro que quedó: el archivo, y si lo creó este pedido (`nuevo`) o ya estaba de antes con ese contenido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registrado {
    pub archivo: Archivo,
    pub nuevo: bool,
}

/// Calcular la huella SHA-256 de un contenido. No hay un crate aprobado para hacerlo, así que lo hace PostgreSQL con su
/// función `sha256` (el adaptador de la base).
pub trait CalcularHuella: Send + Sync {
    /// La huella de `bytes`: 64 caracteres hexadecimales en minúscula. Una consulta corta que no deja nada guardado.
    fn huella_de(&self, bytes: &[u8]) -> impl Future<Output = Result<Huella, ErrorAlmacen>> + Send;
}

/// Guardar el registro de un archivo en la base.
pub trait GuardarRegistro: Send + Sync {
    /// Guarda el registro en una transacción corta fijada a su empresa. Es idempotente por `(empresa, huella)`: si ya hay
    /// un archivo con esa huella, no guarda otro y devuelve el que estaba (`nuevo = false`), también si dos pedidos llegan
    /// a la vez. `ruta` es la clave con que el almacén guardó los bytes.
    fn registrar(
        &self,
        empresa: EmpresaId,
        nuevo: &NuevoArchivo,
        huella: &Huella,
        ruta: &str,
    ) -> impl Future<Output = Result<Registrado, ErrorGuardar>> + Send;

    /// ¿Hay un registro de esa empresa con esa huella? Una consulta corta; con una empresa que no existe responde que no. La
    /// usa el caso de uso para decidir si los bytes de un guardado fallido quedaron sin dueño.
    fn hay_registro(
        &self,
        empresa: EmpresaId,
        huella: &Huella,
    ) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
}

/// Guardar los bytes en el almacén (disco local hoy, S3 o R2 mañana).
pub trait GuardarBytes: Send + Sync {
    /// Deja los bytes en el almacén bajo la empresa y la huella, y devuelve su ruta (la clave). Es idempotente: el mismo
    /// contenido otra vez deja el mismo archivo. Un lector nunca ve el archivo a medias.
    fn guardar(
        &self,
        empresa: EmpresaId,
        huella: &Huella,
        bytes: &[u8],
    ) -> impl Future<Output = Result<String, ErrorAlmacen>> + Send;

    /// Quita los bytes de esa empresa y huella. Que no existan no es un error. Solo se llama con bytes que ningún registro usa.
    fn quitar(
        &self,
        empresa: EmpresaId,
        huella: &Huella,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}
