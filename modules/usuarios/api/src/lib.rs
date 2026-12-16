//! Lo único del módulo de usuarios que otros módulos pueden usar. El módulo de identidad lo usa para reconocer a quien
//! inicia sesión (spec 003).

use kernel::{EmpresaId, ErrorAlmacen, Membresia, Permiso, UsuarioId};
use std::future::Future;

/// Una persona del equipo de una empresa, con el nombre que esa empresa le puso.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonaConPermiso {
    pub id: UsuarioId,
    pub nombre: String,
}

/// Cuántas personas devuelve [`ConsultaPersonas::con_permiso`] como máximo.
pub const TOPE_CON_PERMISO: usize = 500;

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
    /// Las personas con membresía activa en la empresa (y no bloqueadas) cuyo rol tiene ese permiso, por nombre y hasta
    /// [`TOPE_CON_PERMISO`]. Sirve para saber a quién se le puede pasar un chat. No decide permisos: quien llama ya los
    /// comprobó.
    fn con_permiso(
        &self,
        empresa: EmpresaId,
        permiso: Permiso,
    ) -> impl Future<Output = Result<Vec<PersonaConPermiso>, ErrorAlmacen>> + Send;
}

/// Comandos que otros módulos pueden pedirle a usuarios. La implementa el servicio de comandos de usuarios y la conecta
/// `apps/api`, sin eventos: al crear una empresa se piden sus roles base.
pub trait AsegurarRolesBase: Send + Sync {
    /// Deja la empresa con los 5 roles base (del sistema). Es idempotente: los que ya tiene no se tocan ni se repiten,
    /// así que se puede reintentar sin duplicar nada. La empresa tiene que existir. No decide permisos: quien la llama
    /// ya los comprobó.
    fn asegurar_roles_base(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}
