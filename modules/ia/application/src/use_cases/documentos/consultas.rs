//! Las consultas de documentos: comprueban `documentos:ver` y leen vistas con [`LeerDocumentos`]. No escriben (lo vigila
//! `architecture-tests`).

use super::{ErrorDocumentos, exigir_permiso};
use crate::ports::inbound::ConsultasDocumentos;
use crate::ports::outbound::{DocumentoVista, EmpresasDeDocumentos, LeerDocumentos};
use ia_domain::DocumentoId;
use kernel::{Actor, EmpresaId, Limite, Pagina, Permiso};

/// Las consultas con su almacén de lectura y la consulta a empresas (DIP).
pub struct ServicioConsultasDocumentos<L, E> {
    lectura: L,
    empresas: E,
}

impl<L, E> ServicioConsultasDocumentos<L, E> {
    /// Arma el servicio; `apps/api` le pasa los adaptadores de `ia-outbound`.
    pub fn nuevo(lectura: L, empresas: E) -> Self {
        Self { lectura, empresas }
    }
}

impl<L: LeerDocumentos, E: EmpresasDeDocumentos> ConsultasDocumentos for ServicioConsultasDocumentos<L, E> {
    /// Una página por id con [`LeerDocumentos::listar`] y [`Pagina::desde_filas`].
    async fn listar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        despues: Option<DocumentoId>,
        limite: Limite,
    ) -> Result<Pagina<DocumentoVista, DocumentoId>, ErrorDocumentos> {
        exigir_permiso(&self.empresas, actor, empresa, Permiso::DocumentosVer).await?;
        let filas = self.lectura.listar(empresa, despues, limite).await?;
        Ok(Pagina::desde_filas(filas, limite, |d| d.id))
    }

    /// Un documento con [`LeerDocumentos::ver`]; uno de otra empresa no existe.
    async fn ver(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        documento: DocumentoId,
    ) -> Result<DocumentoVista, ErrorDocumentos> {
        exigir_permiso(&self.empresas, actor, empresa, Permiso::DocumentosVer).await?;
        self.lectura
            .ver(empresa, documento)
            .await?
            .ok_or(ErrorDocumentos::NoExiste)
    }
}
