//! Puerto de entrada de los comandos: lo que cambia personas y membresías. Datos simples; el caso de uso los valida
//! (ARCH-03).

use crate::use_cases::ErrorUsuarios;
use crate::vista::{MiembroVista, PermisosRolVista};
use kernel::{Actor, EmpresaId, RolId, UsuarioId, Version};
use std::future::Future;

/// Sumar una persona a una empresa con un rol.
#[derive(Debug, Clone)]
pub struct AgregarPersona {
    pub correo: String,
    pub nombre: String,
    pub rol_id: RolId,
}

/// Cambiar el rol de una persona; exige la versión que se leyó.
#[derive(Debug, Clone)]
pub struct CambiarRol {
    pub version: Version,
    pub rol_id: RolId,
}

/// Dejar a un rol con exactamente estos permisos (por su código); exige la versión que se leyó.
#[derive(Debug, Clone)]
pub struct CambiarPermisos {
    pub version: Version,
    pub permisos: Vec<String>,
}

/// Todo lo que cambia a las personas de una empresa, siempre en nombre de un [`Actor`] cuyo permiso decide el caso de
/// uso (ARCH-02). Lo implementa [`crate::ServicioComandosUsuarios`] y lo llaman los `POST` y `PATCH` del adaptador HTTP.
pub trait ComandosUsuarios: Send + Sync {
    fn agregar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: AgregarPersona,
    ) -> impl Future<Output = Result<MiembroVista, ErrorUsuarios>> + Send;
    fn cambiar_rol(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        usuario: UsuarioId,
        datos: CambiarRol,
    ) -> impl Future<Output = Result<MiembroVista, ErrorUsuarios>> + Send;
    fn suspender(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> impl Future<Output = Result<MiembroVista, ErrorUsuarios>> + Send;
    fn activar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> impl Future<Output = Result<MiembroVista, ErrorUsuarios>> + Send;
    /// Cambia los permisos de un rol de la empresa (`PUT …/roles/{rol}/permisos`).
    fn cambiar_permisos(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        rol: RolId,
        datos: CambiarPermisos,
    ) -> impl Future<Output = Result<PermisosRolVista, ErrorUsuarios>> + Send;
}
