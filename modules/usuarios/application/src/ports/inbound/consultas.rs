//! Puerto de entrada de las consultas: lo que solo lee personas y roles y devuelve vistas.

use crate::use_cases::ErrorUsuarios;
use crate::vista::{MiembroVista, RolVista};
use kernel::{Actor, EmpresaId, Limite, Pagina, RolId, UsuarioId};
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
}
