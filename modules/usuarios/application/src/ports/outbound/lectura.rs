//! Puertos de salida de las consultas: leer personas, roles y membresías ya armados como vistas, sin pasar por las
//! entidades del dominio.

use crate::vista::{InvitacionVista, MiembroVista, PermisosRolVista, RolVista};
use kernel::{EmpresaId, ErrorAlmacen, Limite, MarcaId, Membresia, Permiso, RolId, UsuarioId};
use std::future::Future;
use usuarios_api::{Destinatario, PersonaConPermiso};
use usuarios_domain::EstadoMembresia;

/// Personas en todas sus empresas, para reconocer a quien inicia sesión.
pub trait PersonasGlobales: Send + Sync {
    fn persona_por_correo(
        &self,
        correo: &str,
    ) -> impl Future<Output = Result<Option<UsuarioId>, ErrorAlmacen>> + Send;
    fn membresias_de(
        &self,
        usuario: UsuarioId,
    ) -> impl Future<Output = Result<Vec<Membresia>, ErrorAlmacen>> + Send;
    /// Las personas activas de la empresa cuyo rol tiene el permiso, por nombre y hasta `TOPE_CON_PERMISO`.
    fn personas_con_permiso(
        &self,
        empresa: EmpresaId,
        permiso: Permiso,
    ) -> impl Future<Output = Result<Vec<PersonaConPermiso>, ErrorAlmacen>> + Send;

    /// Las personas activas (en la empresa y en el CRM) con ese rol, hasta `TOPE_DESTINATARIOS`.
    fn activos_con_rol(
        &self,
        empresa: EmpresaId,
        rol: &str,
    ) -> impl Future<Output = Result<Vec<Destinatario>, ErrorAlmacen>> + Send;
}

/// Los roles de una empresa.
pub trait LeerRoles: Send + Sync {
    /// Los roles de la empresa, ordenados por nombre. Si le falta alguno de los roles base, el adaptador lo crea antes
    /// de devolverlos (en el mismo viaje a la base; decisión 1 de la spec 007). Repetirlo no duplica nada.
    fn roles_de(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Vec<RolVista>, ErrorAlmacen>> + Send;
}

/// Los permisos de un rol.
pub trait LeerPermisosRol: Send + Sync {
    /// El rol con sus permisos y su versión, o `None` si no es de la empresa.
    fn permisos_de_rol(
        &self,
        empresa: EmpresaId,
        rol: RolId,
    ) -> impl Future<Output = Result<Option<PermisosRolVista>, ErrorAlmacen>> + Send;
}

/// Leer membresías.
pub trait LeerMiembros: Send + Sync {
    fn miembro(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> impl Future<Output = Result<Option<MiembroVista>, ErrorAlmacen>> + Send;
    /// Hasta `limite + 1` personas ordenadas por id, después de `despues`.
    fn listar_miembros(
        &self,
        empresa: EmpresaId,
        estado: Option<EstadoMembresia>,
        rol: Option<RolId>,
        despues: Option<UsuarioId>,
        limite: Limite,
    ) -> impl Future<Output = Result<Vec<MiembroVista>, ErrorAlmacen>> + Send;
}

/// El rol (por nombre) de una persona en una empresa y las marcas que le asignaron.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonaConMarcas {
    pub rol: String,
    /// Las marcas asignadas, ordenadas por id; vacío si no tiene ninguna.
    pub marcas: Vec<MarcaId>,
}

/// Leer las marcas asignadas a una persona (spec 019).
pub trait LeerMarcasDePersona: Send + Sync {
    /// Su rol y sus marcas asignadas en esa empresa, o `None` si no es de ella (la de otra empresa no se ve).
    fn marcas_de(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> impl Future<Output = Result<Option<PersonaConMarcas>, ErrorAlmacen>> + Send;

    /// Lo mismo de varias personas de una empresa, en UNA lectura (issue #49): una fila por cada una que es de la empresa; quien no
    /// lo es no sale. Sirve para saber qué marcas ve cada asesor de un chat sin una consulta por asesor.
    fn marcas_de_varias(
        &self,
        empresa: EmpresaId,
        usuarios: &[UsuarioId],
    ) -> impl Future<Output = Result<Vec<(UsuarioId, PersonaConMarcas)>, ErrorAlmacen>> + Send;
}

/// Cuántas invitaciones devuelve [`LeerInvitaciones::pendientes`] como máximo.
pub const TOPE_PENDIENTES: u16 = 200;

/// Leer invitaciones.
pub trait LeerInvitaciones: Send + Sync {
    /// Las invitaciones sin resolver de la empresa (pendientes y vencidas), de la más nueva a la más vieja, hasta
    /// [`TOPE_PENDIENTES`].
    fn pendientes(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Vec<InvitacionVista>, ErrorAlmacen>> + Send;
}
