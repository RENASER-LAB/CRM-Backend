//! Lo único del módulo de usuarios que otros módulos pueden usar. El módulo de identidad lo usa para reconocer a quien
//! inicia sesión (spec 003).

use kernel::{ErrorAlmacen, Membresia, UsuarioId};
use std::future::Future;

/// Consultas sobre las personas del CRM. La implementa el caso de uso de usuarios y la conecta `apps/api`.
pub trait ConsultaPersonas: Send + Sync {
    /// La persona con ese correo (ya normalizado en minúsculas), si existe.
    fn por_correo(
        &self,
        correo: &str,
    ) -> impl Future<Output = Result<Option<UsuarioId>, ErrorAlmacen>> + Send;
    /// Todas sus membresías, en todas sus empresas, con su rol y si están activas.
    fn membresias(
        &self,
        usuario: UsuarioId,
    ) -> impl Future<Output = Result<Vec<Membresia>, ErrorAlmacen>> + Send;
}
