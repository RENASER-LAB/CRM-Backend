//! Puerto de entrada de las consultas: lo que solo lee empresas y devuelve vistas.

use crate::use_cases::ErrorEmpresas;
use crate::vista::EmpresaVista;
use kernel::{Actor, EmpresaId, Limite, Pagina};
use std::future::Future;

/// Cómo filtrar y paginar la lista de empresas.
#[derive(Debug, Clone)]
pub struct FiltroEmpresas {
    pub estado: Option<String>,
    pub despues: Option<EmpresaId>,
    pub limite: Limite,
}

/// Todo lo que lee empresas, siempre en nombre de un [`Actor`] cuyo permiso decide el caso de uso (ARCH-02). Lo
/// implementa [`crate::ServicioConsultasEmpresas`] y lo llaman los `GET` del adaptador HTTP.
pub trait ConsultasEmpresas: Send + Sync {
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
}
