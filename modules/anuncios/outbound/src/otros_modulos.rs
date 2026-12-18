//! Consultas a empresas y usuarios por su API pública (`empresas-api`, `usuarios-api`), nunca por sus tablas (ARCH-04).

use anuncios_application::{ConsultaEmpresa, EstadoEmpresa, LeerMarcasVisibles};
use empresas_api::{ConsultaEmpresas, EstadoEmpresaPublico};
use kernel::{EmpresaId, ErrorAlmacen, MarcasVisibles, UsuarioId};
use std::sync::Arc;
use usuarios_api::ConsultaPersonas;

/// Implementa el puerto de anuncios con [`ConsultaEmpresas::estado`].
pub struct EmpresasPorApi<C>(pub Arc<C>);

impl<C: ConsultaEmpresas> ConsultaEmpresa for EmpresasPorApi<C> {
    /// Traduce el estado público de la empresa al que entiende anuncios.
    async fn estado(&self, empresa: EmpresaId) -> Result<Option<EstadoEmpresa>, ErrorAlmacen> {
        Ok(self.0.estado(empresa).await?.map(|e| match e {
            EstadoEmpresaPublico::Activa => EstadoEmpresa::Activa,
            EstadoEmpresaPublico::Suspendida => EstadoEmpresa::Suspendida,
        }))
    }
}

/// Implementa el puerto de marcas con [`ConsultaPersonas::marcas_visibles`], que ya trae la regla de usuarios.
pub struct MarcasVisiblesDeUsuarios<P>(pub P);

impl<P: ConsultaPersonas> LeerMarcasVisibles for MarcasVisiblesDeUsuarios<P> {
    async fn marcas_visibles(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<MarcasVisibles, ErrorAlmacen> {
        self.0.marcas_visibles(empresa, usuario).await
    }
}
