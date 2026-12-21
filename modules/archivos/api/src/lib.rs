//! Lo único del módulo de archivos que otros módulos pueden usar: guardar los bytes de una imagen o un video de una
//! empresa y volver a leerlos por su id. Quien guarda solo entrega bytes, su tipo y quién los sube; dónde se guardan
//! (disco local hoy, otro almacén mañana) es de archivos. Solo tipos simples: sin HTTP, base ni runtime (ARCH-01).

use kernel::{EmpresaId, ErrorAlmacen};
use std::future::Future;
use uuid::Uuid;

/// Id de un archivo guardado. Lo genera la base con `uuidv7()`; otros módulos lo guardan como referencia (por ejemplo,
/// la lámina de una publicación).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ArchivoId(Uuid);

impl ArchivoId {
    /// Envuelve un `Uuid` que ya existe (el de la base o el que guardó otro módulo).
    pub const fn desde(uuid: Uuid) -> Self {
        Self(uuid)
    }

    /// Devuelve el `Uuid` de adentro, para guardarlo o enviarlo.
    pub const fn valor(self) -> Uuid {
        self.0
    }
}

impl std::fmt::Display for ArchivoId {
    /// Muestra el id como texto, igual que el `Uuid`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// Un archivo leído: sus bytes y su tipo (por ejemplo, `image/png`), para devolverlo o publicarlo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContenidoArchivo {
    pub bytes: Vec<u8>,
    pub tipo_mime: String,
}

/// Por qué no se pudo guardar un archivo.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorGuardarArchivo {
    /// El archivo no sirve (tipo no permitido, vacío o más grande que el tope): reintentar no lo arregla.
    #[error("el archivo no es válido: {0}")]
    Invalido(String),
    /// La empresa no existe.
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    /// `subido_por` no es una persona que exista: no se guarda nada.
    #[error("la persona que sube el archivo no existe")]
    PersonaNoExiste,
    /// El almacén (base o disco) no respondió: se puede reintentar.
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Guarda archivos. La implementa el caso de uso de archivos y la conecta `apps/api`.
pub trait GuardarArchivo: Send + Sync {
    /// Guarda `bytes` como archivo de `empresa`, con su `tipo_mime` (solo `image/png`, `image/jpeg`, `image/webp`, `text/html`, `application/zip` y
    /// `video/mp4`) y, si se sabe, el id de la persona (`usuarios.usuarios`) que lo sube. Es idempotente: el mismo contenido en la misma
    /// empresa devuelve el id del archivo que ya existe (con el tipo con que se guardó la primera vez), sin duplicar ni
    /// el registro ni los bytes. No decide permisos: quien lo llama ya los comprobó.
    fn guardar(
        &self,
        empresa: EmpresaId,
        bytes: Vec<u8>,
        tipo_mime: &str,
        subido_por: Option<Uuid>,
    ) -> impl Future<Output = Result<ArchivoId, ErrorGuardarArchivo>> + Send;
}

/// Lee archivos ya guardados. La implementa el caso de uso de consultas de archivos y la conecta `apps/api`.
pub trait LeerArchivo: Send + Sync {
    /// Los bytes y el tipo del archivo, o `None` si no existe en esa empresa (el de otra empresa tampoco se ve). Un
    /// registro sin sus bytes en el almacén es un error interno, no `None`.
    fn leer(
        &self,
        empresa: EmpresaId,
        id: ArchivoId,
    ) -> impl Future<Output = Result<Option<ContenidoArchivo>, ErrorAlmacen>> + Send;

    /// Entrega la huella original con el contenido para verificar una copia histórica antes de usarla.
    /// Un lector sin acceso al registro de huellas no puede acreditar la procedencia del contenido.
    fn leer_con_huella(
        &self,
        _empresa: EmpresaId,
        _id: ArchivoId,
    ) -> impl Future<Output = Result<Option<(ContenidoArchivo, String)>, ErrorAlmacen>> + Send {
        std::future::ready(Ok(None))
    }
}
