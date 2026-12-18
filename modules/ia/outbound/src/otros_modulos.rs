//! Lo que los documentos (spec 025) preguntan a otros módulos, siempre por su API pública y nunca por sus tablas (ARCH-04):
//! a `empresas` si la empresa está activa y si la marca es suya, y a `usuarios` los roles de la empresa y el rol activo de
//! una persona. Implementan `EmpresasDeDocumentos` y `RolesDeDocumentos`; `apps/api` les pasa los servicios de esos módulos.

use empresas_api::{ConsultaEmpresas, ConsultaMarcas, EstadoEmpresaPublico, EstadoMarcaPublico};
use ia_application::{EmpresasDeDocumentos, RolesDeDocumentos};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId, RolId, UsuarioId};
use std::sync::Arc;
use usuarios_api::RolesDeEmpresa;

/// Empresas y marcas por la API de `empresas`: `C` da el estado de la empresa y `M` sus marcas.
pub struct EmpresasPorApi<C, M> {
    empresas: Arc<C>,
    marcas: Arc<M>,
}

impl<C, M> EmpresasPorApi<C, M> {
    /// Une la consulta de empresas y la de marcas.
    pub fn nuevo(empresas: Arc<C>, marcas: Arc<M>) -> Self {
        Self { empresas, marcas }
    }
}

impl<C: ConsultaEmpresas, M: ConsultaMarcas> EmpresasDeDocumentos for EmpresasPorApi<C, M> {
    /// [`ConsultaEmpresas::estado`]: activa o suspendida; `None` si no existe.
    async fn activa(&self, empresa: EmpresaId) -> Result<Option<bool>, ErrorAlmacen> {
        Ok(self
            .empresas
            .estado(empresa)
            .await?
            .map(|e| e == EstadoEmpresaPublico::Activa))
    }

    /// [`ConsultaMarcas::marca`]: la marca existe en la empresa y está activa (una archivada no recibe documentos nuevos).
    async fn marca_es_de(&self, empresa: EmpresaId, marca: MarcaId) -> Result<bool, ErrorAlmacen> {
        Ok(self
            .marcas
            .marca(empresa, marca)
            .await?
            .is_some_and(|m| m.estado == EstadoMarcaPublico::Activa))
    }
}

/// Roles por la API de `usuarios` ([`RolesDeEmpresa`]).
pub struct RolesPorApi<U>(pub Arc<U>);

impl<U: RolesDeEmpresa> RolesDeDocumentos for RolesPorApi<U> {
    /// [`RolesDeEmpresa::ids_de_roles`].
    async fn ids_de_roles(&self, empresa: EmpresaId) -> Result<Vec<RolId>, ErrorAlmacen> {
        self.0.ids_de_roles(empresa).await
    }

    /// [`RolesDeEmpresa::rol_activo`].
    async fn rol_activo(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<Option<RolId>, ErrorAlmacen> {
        self.0.rol_activo(empresa, usuario).await
    }
}
