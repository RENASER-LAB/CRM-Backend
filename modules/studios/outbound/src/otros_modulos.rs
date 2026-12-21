//! Adaptadores que puentean a otros módulos por su API pública: empresas (si la marca y la empresa están activas) y usuarios
//! (qué marcas ve una persona). Solo traducen tipos; no deciden permisos. Los conecta `apps/api`; los usan los casos de uso de
//! Studios. Es el mismo patrón de `publicaciones-outbound`.

use empresas_api::{ConsultaEmpresas, ConsultaMarcas, EstadoEmpresaPublico, EstadoMarcaPublico};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId, MarcasVisibles, UsuarioId};
use studios_application::ports::outbound::{EstadoDeEmpresa, LeerMarca, LeerMarcasVisibles};
use usuarios_api::ConsultaPersonas;

/// Leer marcas con el módulo de empresas.
#[derive(Clone)]
pub struct MarcasDeEmpresas<M>(pub M);

impl<M: ConsultaMarcas> LeerMarca for MarcasDeEmpresas<M> {
    /// Pregunta [`ConsultaMarcas::marca`]: `Some(true)` activa; la de otra empresa no aparece.
    async fn marca_activa(&self, empresa: EmpresaId, marca: MarcaId) -> Result<Option<bool>, ErrorAlmacen> {
        Ok(self
            .0
            .marca(empresa, marca)
            .await?
            .map(|m| m.estado == EstadoMarcaPublico::Activa))
    }
}

/// Saber si una empresa está activa con el módulo de empresas.
#[derive(Clone)]
pub struct EmpresasActivas<E>(pub E);

impl<E: ConsultaEmpresas> EstadoDeEmpresa for EmpresasActivas<E> {
    /// Pregunta [`ConsultaEmpresas::estado`]: `Some(true)` si está activa.
    async fn esta_activa(&self, empresa: EmpresaId) -> Result<Option<bool>, ErrorAlmacen> {
        Ok(self
            .0
            .estado(empresa)
            .await?
            .map(|e| e == EstadoEmpresaPublico::Activa))
    }
}

/// Saber qué marcas ve una persona con el módulo de usuarios.
#[derive(Clone)]
pub struct MarcasVisiblesDeUsuarios<P>(pub P);

impl<P: ConsultaPersonas> LeerMarcasVisibles for MarcasVisiblesDeUsuarios<P> {
    /// Pregunta [`ConsultaPersonas::marcas_visibles`]: ya trae la regla de todas o solo las asignadas.
    async fn marcas_visibles(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<MarcasVisibles, ErrorAlmacen> {
        self.0.marcas_visibles(empresa, usuario).await
    }
}
