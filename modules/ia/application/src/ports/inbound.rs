//! Puertos de entrada de los documentos de la biblioteca (spec 025): lo que el adaptador HTTP le pide a la aplicación,
//! partido en comandos y consultas (CQRS ligero). Los implementan [`crate::ServicioComandosDocumentos`] y
//! [`crate::ServicioConsultasDocumentos`].

use crate::ports::outbound::DocumentoVista;
use crate::use_cases::{ErrorDocumentos, PasoEmbeddings};
use ia_domain::DocumentoId;
use kernel::{Actor, EmpresaId, ErrorAlmacen, Limite, MarcaId, Pagina, RolId};
use std::future::Future;

/// Lo que llega para subir un documento de texto o markdown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubirDocumento {
    pub titulo: String,
    pub origen: String,
    pub tema: Option<String>,
    pub marca: Option<MarcaId>,
    pub texto: String,
    pub roles: Vec<RolId>,
}

/// Subir, cambiar roles, archivar, reactivar y reintentar documentos. Todos exigen `documentos:manejar` y la empresa activa.
pub trait ComandosDocumentos: Send + Sync {
    /// Sube el documento (025-R1). Devuelve la vista y si es nuevo (`false`: ya existía con ese `origen`).
    fn subir(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        pedido: SubirDocumento,
    ) -> impl Future<Output = Result<(DocumentoVista, bool), ErrorDocumentos>> + Send;

    /// Reemplaza los roles que reciben el documento (025-R5). Vacío: nadie.
    fn cambiar_roles(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        documento: DocumentoId,
        roles: Vec<RolId>,
    ) -> impl Future<Output = Result<DocumentoVista, ErrorDocumentos>> + Send;

    /// Retira el documento de toda búsqueda (025-R13).
    fn archivar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        documento: DocumentoId,
    ) -> impl Future<Output = Result<DocumentoVista, ErrorDocumentos>> + Send;

    /// Devuelve un documento archivado.
    fn reactivar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        documento: DocumentoId,
    ) -> impl Future<Output = Result<DocumentoVista, ErrorDocumentos>> + Send;

    /// Vuelve a intentar los vectores de un documento `fallido` (025-R4).
    fn reintentar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        documento: DocumentoId,
    ) -> impl Future<Output = Result<DocumentoVista, ErrorDocumentos>> + Send;
}

/// Ver documentos. Exigen `documentos:ver`.
pub trait ConsultasDocumentos: Send + Sync {
    /// Una página de documentos de la empresa, por id.
    fn listar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        despues: Option<DocumentoId>,
        limite: Limite,
    ) -> impl Future<Output = Result<Pagina<DocumentoVista, DocumentoId>, ErrorDocumentos>> + Send;

    /// Un documento con sus roles.
    fn ver(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        documento: DocumentoId,
    ) -> impl Future<Output = Result<DocumentoVista, ErrorDocumentos>> + Send;
}

/// Un paso del trabajador de vectores. Lo implementa [`crate::ServicioEmbeddings`]; lo llama en bucle el trabajador
/// supervisado de `ia-inbound`.
pub trait CalcularVectores: Send + Sync {
    /// Toma un documento que espera vectores y avanza con él; [`PasoEmbeddings::SinTrabajo`] si no hay ninguno.
    fn paso(&self) -> impl Future<Output = Result<PasoEmbeddings, ErrorAlmacen>> + Send;
}
