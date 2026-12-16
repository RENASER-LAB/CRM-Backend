//! Consulta al módulo de empresas por su API pública (`empresas-api`), nunca por sus tablas (ARCH-04).

use empresas_api::{ConsultaEmpresas, ConsultaMarcas, EstadoEmpresaPublico};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use std::sync::Arc;
use usuarios_application::ports::outbound::{ConsultaEmpresa, ConsultaMarcasDeEmpresa, EstadoEmpresa};

/// Implementa el puerto de usuarios con cualquier [`ConsultaEmpresas`]; `apps/api` le pasa el servicio de empresas.
pub struct EmpresasPorApi<C>(pub Arc<C>);

impl<C: ConsultaEmpresas> ConsultaEmpresa for EmpresasPorApi<C> {
    /// Pregunta con [`ConsultaEmpresas::estado`] y traduce al estado que entiende usuarios.
    async fn estado(&self, empresa: EmpresaId) -> Result<Option<EstadoEmpresa>, ErrorAlmacen> {
        Ok(self.0.estado(empresa).await?.map(|e| match e {
            EstadoEmpresaPublico::Activa => EstadoEmpresa::Activa,
            EstadoEmpresaPublico::Suspendida => EstadoEmpresa::Suspendida,
        }))
    }
}

/// Implementa el puerto de marcas de usuarios con cualquier [`ConsultaMarcas`]; `apps/api` le pasa el servicio de consultas
/// de marcas de empresas.
pub struct MarcasPorApi<C>(pub Arc<C>);

impl<C: ConsultaMarcas> ConsultaMarcasDeEmpresa for MarcasPorApi<C> {
    /// Pregunta con [`ConsultaMarcas::marcas_activas`] y se queda con los ids: las archivadas no salen.
    async fn activas(&self, empresa: EmpresaId) -> Result<Vec<MarcaId>, ErrorAlmacen> {
        Ok(self
            .0
            .marcas_activas(empresa)
            .await?
            .into_iter()
            .map(|m| m.id)
            .collect())
    }
}
