//! El error que comparten los dos lados.

use kernel::ErrorAlmacen;
use usuarios_domain::ErrorDato;

/// Por qué falló un caso de uso de usuarios.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorUsuarios {
    #[error(transparent)]
    DatoInvalido(#[from] ErrorDato),
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    #[error("la empresa está suspendida")]
    EmpresaSuspendida,
    #[error("la persona no está en la empresa")]
    NoExiste,
    #[error("el rol no está en la empresa")]
    RolNoEncontrado,
    #[error("los permisos de ese rol no se pueden cambiar")]
    RolProtegido,
    #[error("la persona ya está en la empresa")]
    YaEsMiembro,
    #[error("el rol no existe en la empresa")]
    RolNoExiste,
    #[error("la membresía cambió desde que se leyó")]
    ConflictoVersion,
    #[error("el actor no tiene permiso")]
    SinPermiso,
    /// Dar o quitar el rol de Administrador sin ser Administrador de la empresa ni admin-plataforma (issue #45).
    #[error("solo un Administrador da o quita el rol de Administrador")]
    SoloAdministrador,
    /// Cambiarse el rol o suspenderse a sí mismo (013-R15).
    #[error("nadie se cambia el rol ni se suspende a sí mismo")]
    SobreSiMismo,
    /// Quitar o suspender al último Administrador activo de la empresa (013-R15).
    #[error("la empresa no puede quedarse sin un Administrador activo")]
    UltimoAdministrador,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}
