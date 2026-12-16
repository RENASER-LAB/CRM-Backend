//! Puertos de salida de los comandos: escribir membresías y devolver cómo quedaron, como entidad del dominio.

use kernel::{EmpresaId, ErrorAlmacen, Permiso, RolId, UsuarioId, Version};
use std::future::Future;
use usuarios_domain::{EstadoMembresia, Miembro, NuevoMiembro, RolConPermisos};

/// Por qué no se pudo guardar.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorGuardar {
    #[error("la persona ya está en la empresa")]
    YaEsMiembro,
    #[error("el rol no existe en la empresa")]
    RolNoExiste,
    #[error("la persona no está en la empresa")]
    NoExiste,
    #[error("el rol no está en la empresa")]
    RolNoEncontrado,
    #[error("los permisos de ese rol no se pueden cambiar")]
    RolProtegido,
    #[error("la membresía cambió desde que se leyó")]
    ConflictoVersion,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Escribir membresías.
pub trait GuardarMiembro: Send + Sync {
    /// Suma la persona (la crea si su correo es nuevo; si existe, la reutiliza) con el rol dado.
    fn agregar(
        &self,
        empresa: EmpresaId,
        nuevo: &NuevoMiembro,
        rol: RolId,
    ) -> impl Future<Output = Result<Miembro, ErrorGuardar>> + Send;
    /// Cambia el rol solo si la versión coincide.
    fn cambiar_rol(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
        rol: RolId,
        version: Version,
    ) -> impl Future<Output = Result<Miembro, ErrorGuardar>> + Send;
    /// Lleva la membresía a ese estado y sube la versión. Si ya está en él, la devuelve como está, sin cambiarla ni
    /// subir la versión: repetirlo es seguro. [`ErrorGuardar::NoExiste`] si la persona no está en la empresa.
    fn cambiar_estado(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
        estado: EstadoMembresia,
    ) -> impl Future<Output = Result<Miembro, ErrorGuardar>> + Send;
}

/// Escribir los permisos de un rol.
pub trait GuardarPermisosRol: Send + Sync {
    /// Deja al rol con exactamente `permisos` (sin repetir) y sube su versión, solo si `version` coincide. Todo en una
    /// transacción. [`ErrorGuardar::RolNoEncontrado`] si el rol no es de la empresa, [`ErrorGuardar::RolProtegido`] si es
    /// el protegido (`usuarios_domain::es_rol_protegido`) y [`ErrorGuardar::ConflictoVersion`] si cambió desde que se
    /// leyó.
    fn reemplazar_permisos(
        &self,
        empresa: EmpresaId,
        rol: RolId,
        permisos: &[Permiso],
        version: Version,
    ) -> impl Future<Output = Result<RolConPermisos, ErrorGuardar>> + Send;
}

/// Escribir los roles base de una empresa.
pub trait GuardarRolesBase: Send + Sync {
    /// Crea los roles base que le falten a la empresa y deja como están los que ya tiene. Repetirlo no duplica nada.
    fn asegurar_roles_base(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}
