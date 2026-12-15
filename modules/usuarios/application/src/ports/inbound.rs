//! Puerto de entrada: lo que el adaptador HTTP puede pedir. Datos simples; el caso de uso los valida (ARCH-03).

use crate::use_cases::ErrorUsuarios;
use crate::vista::{MiembroVista, RolVista};
use kernel::{Actor, EmpresaId, Limite, Pagina, RolId, UsuarioId, Version};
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

/// Cómo filtrar y paginar las personas de una empresa.
#[derive(Debug, Clone)]
pub struct FiltroMiembros {
    pub estado: Option<String>,
    pub rol_id: Option<RolId>,
    pub despues: Option<UsuarioId>,
    pub limite: Limite,
}

/// Todo lo que se puede hacer con las personas de una empresa, siempre en nombre de un [`Actor`] cuyo permiso decide
/// el caso de uso (ARCH-02). Lo implementa [`crate::ServicioUsuarios`].
pub trait CasosUsuarios: Send + Sync {
    fn roles(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Vec<RolVista>, ErrorUsuarios>> + Send;
    fn agregar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: AgregarPersona,
    ) -> impl Future<Output = Result<MiembroVista, ErrorUsuarios>> + Send;
    fn listar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        filtro: FiltroMiembros,
    ) -> impl Future<Output = Result<Pagina<MiembroVista, UsuarioId>, ErrorUsuarios>> + Send;
    fn ver(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        usuario: UsuarioId,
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
}
