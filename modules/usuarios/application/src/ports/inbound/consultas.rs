//! Puerto de entrada de las consultas: lo que solo lee personas y roles y devuelve vistas.

use crate::use_cases::ErrorUsuarios;
use crate::vista::{MiembroVista, PermisoVista, PermisosRolVista, RolVista};
use kernel::{Actor, EmpresaId, Limite, MarcaId, Pagina, RolId, UsuarioId};
use std::future::Future;

/// Cómo filtrar y paginar las personas de una empresa.
#[derive(Debug, Clone)]
pub struct FiltroMiembros {
    pub estado: Option<String>,
    pub rol_id: Option<RolId>,
    pub despues: Option<UsuarioId>,
    pub limite: Limite,
}

/// Todo lo que lee de las personas de una empresa, siempre en nombre de un [`Actor`] cuyo permiso decide el caso de uso
/// (ARCH-02). Lo implementa [`crate::ServicioConsultasUsuarios`] y lo llaman los `GET` del adaptador HTTP.
pub trait ConsultasUsuarios: Send + Sync {
    fn roles(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Vec<RolVista>, ErrorUsuarios>> + Send;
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
    /// El rol con sus permisos y su versión (`GET …/roles/{rol}/permisos`).
    fn permisos_de_rol(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        rol: RolId,
    ) -> impl Future<Output = Result<PermisosRolVista, ErrorUsuarios>> + Send;
    /// Las marcas asignadas a una persona, ordenadas (`GET …/usuarios/{usuario}/marcas`), con el permiso `marcas:manejar`.
    /// Vacío significa que no tiene restricción. Una persona que no es de la empresa no existe (404).
    fn ver_marcas(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> impl Future<Output = Result<Vec<MarcaId>, ErrorUsuarios>> + Send;
    /// El catálogo de permisos, global y fijo (`GET /v1/permisos`). No lee la base: sale de `kernel::Permiso`.
    fn catalogo_de_permisos(&self) -> Vec<PermisoVista>;
}
