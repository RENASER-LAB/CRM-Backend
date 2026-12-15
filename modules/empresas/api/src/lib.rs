//! Lo único del módulo de empresas que otros módulos pueden usar (ARCH-04 y sección 3 de `arquitectura.md`).

use kernel::{EmpresaId, ErrorAlmacen, Limite};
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
    /// Hasta `limite` ids de empresas (activas y suspendidas), ordenados, de las que vienen después de `despues`. Sirve para
    /// recorrer todas las empresas por páginas, sin cargarlas de golpe: se pide la siguiente con el último id recibido y
    /// se termina cuando llegan menos de `limite`.
    fn ids(
        &self,
        despues: Option<EmpresaId>,
        limite: Limite,
    ) -> impl Future<Output = Result<Vec<EmpresaId>, ErrorAlmacen>> + Send;
    /// El nombre de la empresa, o `None` si no existe. Lo usan los avisos por correo para nombrarla.
    fn nombre(&self, id: EmpresaId) -> impl Future<Output = Result<Option<String>, ErrorAlmacen>> + Send;
}
