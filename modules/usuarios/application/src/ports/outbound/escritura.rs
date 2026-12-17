//! Puertos de salida de los comandos: escribir membresías y devolver cómo quedaron, como entidad del dominio.

use kernel::{Autor, EmpresaId, ErrorAlmacen, MarcaId, Permiso, RolId, UsuarioId, Version};
use std::future::Future;
use usuarios_domain::{EstadoMembresia, Facultad, Miembro, NuevoMiembro, RolConPermisos};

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
    /// Dar o quitar el rol de Administrador sin ser Administrador de la empresa ni admin-plataforma (issue #45).
    #[error("solo un Administrador da o quita el rol de Administrador")]
    SoloAdministrador,
    /// Quitar o suspender al último Administrador activo de la empresa.
    #[error("la empresa no puede quedarse sin un Administrador activo")]
    UltimoAdministrador,
    #[error("la membresía cambió desde que se leyó")]
    ConflictoVersion,
    #[error("hay una marca que no es de la empresa")]
    MarcaNoExiste,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Escribir membresías. Cada método recibe el [`Autor`] del cambio y deja su fila de auditoría en la MISMA transacción:
/// si el cambio falla no queda fila, y si la fila falla no se guarda el cambio (013-R9).
pub trait GuardarMiembro: Send + Sync {
    /// Suma la persona (la crea si su correo es nuevo; si existe, la reutiliza) con el rol dado. Anota `agregar`. Si el rol
    /// es el de Administrador y la `facultad` no lo permite ([`Facultad::puede_cambiar_rol`], con el rol que la base tiene
    /// en esa misma transacción), no guarda nada: [`ErrorGuardar::SoloAdministrador`].
    fn agregar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        nuevo: &NuevoMiembro,
        rol: RolId,
        facultad: Facultad,
    ) -> impl Future<Output = Result<Miembro, ErrorGuardar>> + Send;
    /// Cambia el rol solo si la versión coincide. Anota `cambiar_rol` con el rol de antes y el de ahora. Si el rol de antes o
    /// el de ahora es el de Administrador y la `facultad` no lo permite (la misma regla, con los roles vigentes de esa
    /// transacción), no guarda nada: [`ErrorGuardar::SoloAdministrador`]. Si la persona era un Administrador activo y deja de serlo
    /// (cambia de rol), en la misma transacción: no puede quedar la empresa sin un Administrador activo
    /// ([`ErrorGuardar::UltimoAdministrador`], con un candado por empresa que aguanta dos cambios a la vez) y se anulan, con su
    /// auditoría, sus invitaciones pendientes con rol de Administrador.
    fn cambiar_rol(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        usuario: UsuarioId,
        rol: RolId,
        version: Version,
        facultad: Facultad,
    ) -> impl Future<Output = Result<Miembro, ErrorGuardar>> + Send;
    /// Lleva la membresía a ese estado y sube la versión. Si ya está en él, la devuelve como está, sin cambiarla ni
    /// subir la versión: repetirlo es seguro, y como no cambió nada, no anota nada. Si cambió, anota `suspender` o
    /// `activar`. [`ErrorGuardar::NoExiste`] si la persona no está en la empresa. Si la persona es Administrador (con el rol
    /// que la base tiene en esa misma transacción) y la `facultad` no lo permite ([`Facultad::puede_cambiar_rol`]), no guarda
    /// nada: [`ErrorGuardar::SoloAdministrador`]. Si suspende a un Administrador activo, en la misma transacción y con el mismo
    /// candado por empresa que [`Self::cambiar_rol`]: [`ErrorGuardar::UltimoAdministrador`] si era el último, y si no, se anulan
    /// con su auditoría sus invitaciones pendientes con rol de Administrador.
    fn cambiar_estado(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        usuario: UsuarioId,
        estado: EstadoMembresia,
        facultad: Facultad,
    ) -> impl Future<Output = Result<Miembro, ErrorGuardar>> + Send;
}

/// Escribir los permisos de un rol. Como [`GuardarMiembro`], recibe el [`Autor`] y deja su fila de auditoría en la MISMA
/// transacción (spec 013, D3: cada cambio de permisos queda anotado).
pub trait GuardarPermisosRol: Send + Sync {
    /// Deja al rol con exactamente `permisos` (sin repetir) y sube su versión, solo si `version` coincide. Todo en una
    /// transacción. [`ErrorGuardar::RolNoEncontrado`] si el rol no es de la empresa, [`ErrorGuardar::RolProtegido`] si es
    /// el protegido (el Administrador, `usuarios_domain::es_rol_administrador`) y [`ErrorGuardar::ConflictoVersion`] si cambió desde que se
    /// leyó. Si de verdad cambió algún permiso, anota `cambiar_permisos` sobre el rol con los quitados y los agregados;
    /// si pidió los mismos que ya tenía, sube la versión y no anota nada.
    fn reemplazar_permisos(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        rol: RolId,
        permisos: &[Permiso],
        version: Version,
    ) -> impl Future<Output = Result<RolConPermisos, ErrorGuardar>> + Send;
}

/// Escribir las marcas asignadas a una persona. Como los otros de escritura, recibe el [`Autor`] y deja su fila de
/// auditoría en la MISMA transacción (013-R9).
pub trait GuardarMarcasDePersona: Send + Sync {
    /// Deja a la persona con exactamente `marcas` (sin repetir; vacío quita todas) en una transacción: agrega las que le
    /// faltan y borra las que sobran, y repetirlo no cambia nada. Devuelve cómo quedaron, ordenadas por id.
    /// [`ErrorGuardar::NoExiste`] si la persona no está en la empresa y [`ErrorGuardar::MarcaNoExiste`] si la base rechaza
    /// una marca por ser de otra empresa. Si el conjunto de verdad cambió, anota `asignar_marcas` sobre la persona con
    /// las marcas de antes y las de ahora; si pidió el mismo conjunto, no anota nada.
    fn reemplazar_marcas(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        usuario: UsuarioId,
        marcas: &[MarcaId],
    ) -> impl Future<Output = Result<Vec<MarcaId>, ErrorGuardar>> + Send;
}

/// Escribir los roles base de una empresa.
pub trait GuardarRolesBase: Send + Sync {
    /// Crea los roles base que le falten a la empresa y deja como están los que ya tiene. Repetirlo no duplica nada.
    fn asegurar_roles_base(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}
