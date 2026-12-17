//! Puertos de salida del lado de escribir: guardar una publicación nueva, ponerle la imagen a una lámina, cargarla por el
//! dominio y dejarla por aprobar. Los implementa `publicaciones-outbound` (PostgreSQL); en las pruebas del caso de uso,
//! dobles con el mismo contrato (LSP). Cada puerto hace una sola cosa (ISP). Los usa el caso de uso `producir`.

use super::auditoria::DatosAuditoria;
use super::avisos::AvisoDePublicacion;
use super::identidad::PublicacionId;
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use publicaciones_domain::{ErrorPublicacion, Publicacion};
use std::future::Future;
use uuid::Uuid;

/// La imagen guardada de una lámina: su orden (desde 1) y el id del archivo en el módulo de archivos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArchivoDeLamina {
    pub orden: u16,
    pub archivo: Uuid,
}

/// Una publicación para guardar por primera vez: el dominio ya validó su contenido ([`Publicacion::nueva_borrador`]) y aquí
/// van los datos que el dominio no lleva (ids y autor, ARCH-05). El origen es siempre «ia» y el destino «ninguno».
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicacionNueva {
    pub id: PublicacionId,
    pub empresa: EmpresaId,
    pub marca: MarcaId,
    /// Id de la persona (`usuarios.usuarios`) que pidió la publicación: la base lo exige con una clave foránea (issue #46).
    pub autor: Uuid,
    /// Campaña a la que pertenece, si la hay (las campañas todavía no existen como tabla).
    pub campana: Option<Uuid>,
    pub publicacion: Publicacion,
    /// Si viene, la fila de auditoría se guarda en la misma transacción que la publicación.
    pub auditoria: Option<DatosAuditoria>,
    /// Lo que el agente dejó dicho para quien aprueba; se guarda en la misma transacción que la publicación.
    pub avisos: Vec<AvisoDePublicacion>,
}

/// Qué impidió guardar la publicación nueva.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorGuardarPublicacion {
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    #[error("la marca no existe en la empresa")]
    MarcaNoExiste,
    /// Una publicación nace en borrador: guardar otra cosa es un error de quien llama.
    #[error("una publicación nueva solo se guarda en borrador")]
    SoloBorrador,
    /// Las láminas nacen sin imagen: la imagen se asigna después con [`GuardarArchivoDeLamina`].
    #[error("las láminas nuevas no pueden traer imagen: se asigna después")]
    LaminasConImagen,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Guardar una publicación nueva con sus láminas (sin imagen) y sus hashtags.
pub trait GuardarPublicacion: Send + Sync {
    /// Guarda todo en una transacción corta de la empresa. Es idempotente por `(empresa, id)`: si el id ya existe, no
    /// toca nada y devuelve `false`; si lo creó, `true`. Con dos pedidos a la vez gana uno y el otro devuelve `false`.
    fn guardar(
        &self,
        nueva: &PublicacionNueva,
    ) -> impl Future<Output = Result<bool, ErrorGuardarPublicacion>> + Send;
}

/// Qué impidió ponerle la imagen a una lámina.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorGuardarLamina {
    /// La publicación o la lámina no existen (o son de otra empresa).
    #[error("la lámina no existe")]
    NoExiste,
    /// Con la publicación ya enviada a aprobación, las imágenes no se cambian.
    #[error("la publicación ya no está en borrador")]
    NoEsBorrador,
    /// El archivo no existe en esa empresa.
    #[error("el archivo no existe en la empresa")]
    ArchivoNoExiste,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Asignar la imagen (el archivo guardado) a una lámina de una publicación en borrador.
pub trait GuardarArchivoDeLamina: Send + Sync {
    /// Deja `archivo` en la lámina `orden`. Repetir con otro archivo lo reemplaza (el reintento de QA genera otra
    /// imagen); repetir con el mismo no cambia nada. Con `auditoria`, deja su fila en la misma transacción.
    fn asignar(
        &self,
        empresa: EmpresaId,
        publicacion: PublicacionId,
        orden: u16,
        archivo: Uuid,
        auditoria: Option<&DatosAuditoria>,
    ) -> impl Future<Output = Result<(), ErrorGuardarLamina>> + Send;
}

/// Una publicación armada otra vez desde la base, con los datos que el dominio no lleva.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicacionCargada {
    pub id: PublicacionId,
    pub empresa: EmpresaId,
    pub marca: MarcaId,
    pub autor: Uuid,
    pub campana: Option<Uuid>,
    pub publicacion: Publicacion,
    /// Los archivos de las láminas que ya tienen imagen, por orden.
    pub archivos: Vec<ArchivoDeLamina>,
}

/// Cargar una publicación como entidad del dominio, para cambiarla por sus métodos con intención.
pub trait CargarPublicacion: Send + Sync {
    /// `None` si no existe o es de otra empresa. Un dato roto en la base (por ejemplo un formato que el agente no
    /// produce) es un error del almacén con el id, nunca el contenido.
    fn cargar(
        &self,
        empresa: EmpresaId,
        id: PublicacionId,
    ) -> impl Future<Output = Result<Option<PublicacionCargada>, ErrorAlmacen>> + Send;
}

/// Qué impidió dejar la publicación por aprobar.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorEnviarAprobacion {
    #[error("la publicación no existe")]
    NoExiste,
    /// El dominio no la deja pasar: no está en borrador o le falta la imagen de una lámina.
    #[error(transparent)]
    Regla(#[from] ErrorPublicacion),
    /// Otro pedido la cambió mientras tanto (ya no estaba en borrador al guardar).
    #[error("otro pedido cambió la publicación primero")]
    Cambiada,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Pasar una publicación de borrador a «por aprobar». Es lo único que el agente hace con el estado.
pub trait DejarPorAprobar: Send + Sync {
    /// Carga la publicación, llama a [`Publicacion::enviar_a_aprobacion`] y guarda el estado solo si en la base seguía en
    /// borrador, y con `auditoria` deja su fila en la misma transacción. No existe un puerto equivalente hacia «aprobada»
    /// ni «descartada» (requisito 8 de la spec 012).
    fn dejar_por_aprobar(
        &self,
        empresa: EmpresaId,
        id: PublicacionId,
        auditoria: Option<&DatosAuditoria>,
    ) -> impl Future<Output = Result<(), ErrorEnviarAprobacion>> + Send;
}
