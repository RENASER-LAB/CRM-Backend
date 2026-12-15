//! Consulta al módulo de empresas por su API pública (`empresas-api`), nunca por sus tablas (ARCH-04).

use contactos_application::ports::outbound::{ConsultaEmpresa, EstadoEmpresa};
use empresas_api::{ConsultaEmpresas, EstadoEmpresaPublico};
use kernel::{EmpresaId, ErrorAlmacen};
use std::sync::Arc;

/// Implementa el puerto de contactos con cualquier [`ConsultaEmpresas`]; `apps/api` le pasa el servicio de empresas.
pub struct EmpresasPorApi<C>(pub Arc<C>);

impl<C: ConsultaEmpresas> ConsultaEmpresa for EmpresasPorApi<C> {
    /// Pregunta con [`ConsultaEmpresas::estado`] y traduce al estado que entiende contactos.
    async fn estado(&self, empresa: EmpresaId) -> Result<Option<EstadoEmpresa>, ErrorAlmacen> {
        Ok(self.0.estado(empresa).await?.map(|e| match e {
            EstadoEmpresaPublico::Activa => EstadoEmpresa::Activa,
            EstadoEmpresaPublico::Suspendida => EstadoEmpresa::Suspendida,
        }))
    }
}
