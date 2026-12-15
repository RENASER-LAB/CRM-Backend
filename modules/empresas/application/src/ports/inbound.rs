//! Puerto de entrada: lo que el adaptador HTTP puede pedirle al módulo. Usa datos simples, no tipos del dominio
//! (ARCH-03): el caso de uso los valida.

use crate::use_cases::ErrorEmpresas;
use crate::vista::EmpresaVista;
use kernel::{Actor, EmpresaId, Limite, Pagina, Version};
use std::future::Future;

/// Datos para crear una empresa, tal como llegan.
#[derive(Debug, Clone)]
pub struct CrearEmpresa {
    pub nombre: String,
    pub slug: String,
    pub ruc: Option<String>,
    pub zona_horaria: Option<String>,
}

/// Datos para editar una empresa. `ruc: Some(None)` quita el RUC.
#[derive(Debug, Clone)]
pub struct EditarEmpresa {
    pub version: Version,
    pub nombre: Option<String>,
    pub ruc: Option<Option<String>>,
    pub zona_horaria: Option<String>,
}

/// Cómo filtrar y paginar la lista de empresas.
#[derive(Debug, Clone)]
pub struct FiltroEmpresas {
    pub estado: Option<String>,
    pub despues: Option<EmpresaId>,
    pub limite: Limite,
}

/// Todo lo que se puede hacer con empresas, siempre en nombre de un [`Actor`] cuyo permiso decide el caso de uso
/// (ARCH-02). Lo implementa [`crate::ServicioEmpresas`].
pub trait CasosEmpresas: Send + Sync {
    fn crear(
        &self,
        actor: &Actor,
        datos: CrearEmpresa,
    ) -> impl Future<Output = Result<EmpresaVista, ErrorEmpresas>> + Send;
    fn listar(
        &self,
        actor: &Actor,
        filtro: FiltroEmpresas,
    ) -> impl Future<Output = Result<Pagina<EmpresaVista, EmpresaId>, ErrorEmpresas>> + Send;
    fn ver(
        &self,
        actor: &Actor,
        id: EmpresaId,
    ) -> impl Future<Output = Result<EmpresaVista, ErrorEmpresas>> + Send;
    fn editar(
        &self,
        actor: &Actor,
        id: EmpresaId,
        datos: EditarEmpresa,
    ) -> impl Future<Output = Result<EmpresaVista, ErrorEmpresas>> + Send;
    fn suspender(
        &self,
        actor: &Actor,
        id: EmpresaId,
    ) -> impl Future<Output = Result<EmpresaVista, ErrorEmpresas>> + Send;
    fn activar(
        &self,
        actor: &Actor,
        id: EmpresaId,
    ) -> impl Future<Output = Result<EmpresaVista, ErrorEmpresas>> + Send;
}
