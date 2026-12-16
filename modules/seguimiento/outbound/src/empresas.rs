//! Consulta al módulo de empresas por su API pública (`empresas-api`), nunca por sus tablas (ARCH-04).

use empresas_api::{ConsultaEmpresas, EstadoEmpresaPublico};
use kernel::{EmpresaId, ErrorAlmacen};
use seguimiento_application::ports::outbound::{ConsultaEmpresa, EstadoEmpresa, ZONA_POR_DEFECTO};
use std::sync::Arc;

/// Implementa el puerto de seguimiento con cualquier [`ConsultaEmpresas`]; `apps/api` le pasa el servicio de empresas.
pub struct EmpresasPorApi<C>(pub Arc<C>);

impl<C: ConsultaEmpresas> ConsultaEmpresa for EmpresasPorApi<C> {
    /// Pregunta con [`ConsultaEmpresas::estado`] y traduce al estado que entiende seguimiento.
    async fn estado(&self, empresa: EmpresaId) -> Result<Option<EstadoEmpresa>, ErrorAlmacen> {
        Ok(self.0.estado(empresa).await?.map(|e| match e {
            EstadoEmpresaPublico::Activa => EstadoEmpresa::Activa,
            EstadoEmpresaPublico::Suspendida => EstadoEmpresa::Suspendida,
        }))
    }

    /// Pregunta con [`ConsultaEmpresas::zona_horaria`]; sin respuesta (la empresa no existe), la zona por defecto.
    async fn zona_horaria(&self, empresa: EmpresaId) -> Result<String, ErrorAlmacen> {
        Ok(self
            .0
            .zona_horaria(empresa)
            .await?
            .unwrap_or_else(|| ZONA_POR_DEFECTO.to_owned()))
    }
}
