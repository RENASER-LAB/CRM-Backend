//! Puerto de entrada de las consultas de marcas: lo que solo lee y devuelve vistas.

use crate::use_cases::ErrorEmpresas;
use crate::vista::MarcaVista;
use kernel::{Actor, EmpresaId, Limite, MarcaId, Pagina};
use std::future::Future;

/// Cómo filtrar y paginar la lista de marcas de una empresa.
#[derive(Debug, Clone)]
pub struct FiltroMarcas {
    pub estado: Option<String>,
    pub despues: Option<MarcaId>,
    pub limite: Limite,
}

/// Todo lo que lee marcas, siempre en nombre de un [`Actor`] cuyo permiso decide el caso de uso (ARCH-02). Lo
/// implementa [`crate::ServicioConsultasMarcas`] y lo llaman los `GET` del adaptador HTTP.
pub trait ConsultasMarcas: Send + Sync {
    fn listar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        filtro: FiltroMarcas,
    ) -> impl Future<Output = Result<Pagina<MarcaVista, MarcaId>, ErrorEmpresas>> + Send;
    fn ver(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: MarcaId,
    ) -> impl Future<Output = Result<MarcaVista, ErrorEmpresas>> + Send;
}
