//! Consulta al módulo de empresas por su API pública (`empresas-api`), nunca por sus tablas (ARCH-04).

use empresas_api::{ConsultaEmpresas, ConsultaMarcas, EstadoEmpresaPublico};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use seguimiento_application::ports::outbound::{
    ConsultaEmpresa, ConsultaMarca, EstadoEmpresa, ZONA_POR_DEFECTO,
};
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

/// Lo mismo que [`EmpresasPorApi`] más la pregunta por las marcas de la empresa ([`ConsultaMarca`]): el servicio de empresas (`C`) dice
/// el estado y la zona, y el de marcas (`M`) dice si una marca es de la empresa. `apps/api` se lo da al servicio de comandos, que
/// lo necesita para el registro desde una landing; las consultas siguen con [`EmpresasPorApi`].
pub struct EmpresasYMarcasPorApi<C, M>(pub Arc<C>, pub Arc<M>);

impl<C: ConsultaEmpresas, M: Send + Sync> ConsultaEmpresa for EmpresasYMarcasPorApi<C, M> {
    /// Delega en [`EmpresasPorApi::estado`].
    async fn estado(&self, empresa: EmpresaId) -> Result<Option<EstadoEmpresa>, ErrorAlmacen> {
        EmpresasPorApi(Arc::clone(&self.0)).estado(empresa).await
    }

    /// Delega en [`EmpresasPorApi::zona_horaria`].
    async fn zona_horaria(&self, empresa: EmpresaId) -> Result<String, ErrorAlmacen> {
        EmpresasPorApi(Arc::clone(&self.0)).zona_horaria(empresa).await
    }
}

impl<C: Send + Sync, M: ConsultaMarcas> ConsultaMarca for EmpresasYMarcasPorApi<C, M> {
    /// Pregunta con [`ConsultaMarcas::marca`], que solo mira las marcas de esa empresa: una de otra empresa o inexistente es `false`.
    async fn existe(&self, empresa: EmpresaId, marca: MarcaId) -> Result<bool, ErrorAlmacen> {
        Ok(self.1.marca(empresa, marca).await?.is_some())
    }
}
