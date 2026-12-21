//! Las consultas de anuncios: listar las cuentas (`anuncios:ver`) y la biblioteca de una marca (`marcas:ver`). Leen vistas con
//! [`LeerAnuncios`]. También implementa [`ConsultaAnuncios`], lo que otros módulos le piden a anuncios (sin actor).

use super::error::ErrorAnuncios;
use crate::acceso::decidir;
use crate::ports::{ConsultaEmpresa, LeerAnuncios, LeerMarcasVisibles, VistaCuenta, VistaRecurso};
use anuncios_api::{ConsultaAnuncios, CuentaAnunciosId, CuentaLeida, PixelLeido, RecursoId};
use kernel::{Actor, EmpresaId, ErrorAlmacen, MarcaId, Permiso};
use std::future::Future;

/// Las consultas que ofrece anuncios a su adaptador HTTP.
pub trait ConsultasAnuncios: Send + Sync {
    fn cuentas(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Vec<VistaCuenta>, ErrorAnuncios>> + Send;

    fn recursos(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        marca: MarcaId,
    ) -> impl Future<Output = Result<Vec<VistaRecurso>, ErrorAnuncios>> + Send;
}

/// Implementa [`ConsultasAnuncios`] y [`ConsultaAnuncios`] sobre el puerto de lectura.
pub struct ServicioConsultasAnuncios<L, E, M> {
    leer: L,
    empresas: E,
    marcas: M,
}

impl<L, E, M> ServicioConsultasAnuncios<L, E, M> {
    pub fn nuevo(leer: L, empresas: E, marcas: M) -> Self {
        Self {
            leer,
            empresas,
            marcas,
        }
    }
}

impl<L: LeerAnuncios, E: ConsultaEmpresa, M: LeerMarcasVisibles> ConsultasAnuncios
    for ServicioConsultasAnuncios<L, E, M>
{
    /// Las cuentas de la empresa, sin `secreto_ref`.
    async fn cuentas(&self, actor: &Actor, empresa: EmpresaId) -> Result<Vec<VistaCuenta>, ErrorAnuncios> {
        decidir(
            &self.empresas,
            &self.marcas,
            actor,
            empresa,
            Permiso::AnunciosVer,
            false,
            None,
        )
        .await?;
        Ok(self.leer.cuentas(empresa).await?)
    }

    /// La biblioteca de una marca que la persona ve.
    async fn recursos(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        marca: MarcaId,
    ) -> Result<Vec<VistaRecurso>, ErrorAnuncios> {
        decidir(
            &self.empresas,
            &self.marcas,
            actor,
            empresa,
            Permiso::MarcasVer,
            false,
            Some(marca),
        )
        .await?;
        Ok(self.leer.recursos(empresa, marca).await?)
    }
}

impl<L: LeerAnuncios, E: ConsultaEmpresa, M: LeerMarcasVisibles> ConsultaAnuncios
    for ServicioConsultasAnuncios<L, E, M>
{
    /// Reúne las cuentas con Pixel sin exponer sus datos al listado de campañas.
    async fn cuentas_con_pixel(&self, empresa: EmpresaId) -> Result<Vec<CuentaAnunciosId>, ErrorAlmacen> {
        Ok(self
            .leer
            .cuentas(empresa)
            .await?
            .into_iter()
            .filter(|c| c.pixel_recurso_id.is_some())
            .map(|c| c.id)
            .collect())
    }

    /// La cuenta, conectada o no, y su Pixel por defecto.
    async fn cuenta(
        &self,
        empresa: EmpresaId,
        cuenta: CuentaAnunciosId,
    ) -> Result<Option<CuentaLeida>, ErrorAlmacen> {
        Ok(self.leer.cuenta(empresa, cuenta).await?.map(|c| CuentaLeida {
            id: c.id,
            conectada: c.estado == "conectada",
            pixel: c.pixel_recurso_id,
        }))
    }

    /// El receptor ya conoce la marca del producto y la contrasta con la obtenida en esta única lectura.
    async fn pixel_de_registro(
        &self,
        empresa: EmpresaId,
        cuenta: CuentaAnunciosId,
        seleccion: Option<RecursoId>,
    ) -> Result<Option<(RecursoId, Option<MarcaId>)>, ErrorAlmacen> {
        self.leer.pixel_de_registro(empresa, cuenta, seleccion).await
    }

    /// El recurso si es un Pixel de la empresa.
    async fn pixel(
        &self,
        empresa: EmpresaId,
        recurso: RecursoId,
    ) -> Result<Option<PixelLeido>, ErrorAlmacen> {
        self.leer.pixel(empresa, recurso).await
    }
}
