//! Puertos de salida de los comandos: escribir membresías y devolver cómo quedaron, como entidad del dominio.

use kernel::{Autor, EmpresaId, ErrorAlmacen, RolId, UsuarioId, Version};
use std::future::Future;
use usuarios_domain::{EstadoMembresia, Miembro, NuevoMiembro};

/// Por qué no se pudo guardar.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorGuardar {
    #[error("la persona ya está en la empresa")]
    YaEsMiembro,
    #[error("el rol no existe en la empresa")]
    RolNoExiste,
    #[error("la persona no está en la empresa")]
    NoExiste,
    #[error("la membresía cambió desde que se leyó")]
    ConflictoVersion,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Escribir membresías. Cada método recibe el [`Autor`] del cambio y deja su fila de auditoría en la MISMA transacción:
/// si el cambio falla no queda fila, y si la fila falla no se guarda el cambio (013-R9).
pub trait GuardarMiembro: Send + Sync {
    /// Suma la persona (la crea si su correo es nuevo; si existe, la reutiliza) con el rol dado. Anota `agregar`.
    fn agregar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        nuevo: &NuevoMiembro,
        rol: RolId,
    ) -> impl Future<Output = Result<Miembro, ErrorGuardar>> + Send;
    /// Cambia el rol solo si la versión coincide. Anota `cambiar_rol` con el rol de antes y el de ahora.
    fn cambiar_rol(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        usuario: UsuarioId,
        rol: RolId,
        version: Version,
    ) -> impl Future<Output = Result<Miembro, ErrorGuardar>> + Send;
    /// Lleva la membresía a ese estado y sube la versión. Si ya está en él, la devuelve como está, sin cambiarla ni
    /// subir la versión: repetirlo es seguro, y como no cambió nada, no anota nada. Si cambió, anota `suspender` o
    /// `activar`. [`ErrorGuardar::NoExiste`] si la persona no está en la empresa.
    fn cambiar_estado(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        usuario: UsuarioId,
        estado: EstadoMembresia,
    ) -> impl Future<Output = Result<Miembro, ErrorGuardar>> + Send;
}

/// Escribir los roles base de una empresa.
pub trait GuardarRolesBase: Send + Sync {
    /// Crea los roles base que le falten a la empresa y deja como están los que ya tiene. Repetirlo no duplica nada.
    fn asegurar_roles_base(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}
