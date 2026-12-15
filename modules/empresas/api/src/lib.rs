//! Lo único del módulo de empresas que otros módulos pueden usar (ARCH-04 y sección 3 de `arquitectura.md`).

use kernel::{EmpresaId, ErrorAlmacen};
use std::future::Future;

/// Estado de una empresa tal como lo ven los otros módulos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoEmpresaPublico {
    Activa,
    Suspendida,
}

/// Consulta que otros módulos hacen a empresas. La implementa el caso de uso de empresas y la conecta `apps/api`.
pub trait ConsultaEmpresas: Send + Sync {
    /// El estado de la empresa, o `None` si no existe.
    fn estado(
        &self,
        id: EmpresaId,
    ) -> impl Future<Output = Result<Option<EstadoEmpresaPublico>, ErrorAlmacen>> + Send;
}
