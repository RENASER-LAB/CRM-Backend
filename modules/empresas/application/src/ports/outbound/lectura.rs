//! Puerto de salida de las consultas: leer empresas ya armadas como vistas, sin pasar por la entidad.

use crate::vista::EmpresaVista;
use empresas_domain::EstadoEmpresa;
use kernel::{EmpresaId, ErrorAlmacen, Limite};
use std::future::Future;

/// Leer empresas.
pub trait LeerEmpresas: Send + Sync {
    /// La empresa tal como se muestra, o `None` si no existe.
    fn ver(&self, id: EmpresaId) -> impl Future<Output = Result<Option<EmpresaVista>, ErrorAlmacen>> + Send;
    /// Hasta `limite + 1` empresas ordenadas por id, después de `despues`: la de más indica que hay otra página.
    fn listar(
        &self,
        estado: Option<EstadoEmpresa>,
        despues: Option<EmpresaId>,
        limite: Limite,
    ) -> impl Future<Output = Result<Vec<EmpresaVista>, ErrorAlmacen>> + Send;
}
