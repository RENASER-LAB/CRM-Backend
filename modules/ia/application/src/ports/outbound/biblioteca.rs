//! Puertos de salida de la biblioteca, partidos por intención (ISP, CQRS ligero): leer buscando por texto completo
//! (consulta) y marcar una fuente como usada por una marca (comando). Los implementa `ia-outbound`; en las pruebas, dobles con el mismo
//! contrato (LSP).

use ia_api::FragmentoEncontrado;
use ia_domain::{Consulta, LimiteBusqueda};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId, RolId};
use std::future::Future;
use uuid::Uuid;

/// Buscar en la biblioteca.
pub trait LeerBiblioteca: Send + Sync {
    /// Los fragmentos de documentos listos de la empresa que responden a `consulta` (a cualquiera de sus palabras), del más
    /// al menos relevante, con a lo sumo dos por documento y hasta `limite`. Con `marca`: primero los documentos de esa marca
    /// y luego los comunes, sin los que esa marca ya usó; sin `marca`, todos. Solo documentos que se entregan a `rol`
    /// (spec 025, 025-R9): el filtro va en la misma consulta.
    fn buscar(
        &self,
        empresa: EmpresaId,
        rol: RolId,
        marca: Option<MarcaId>,
        consulta: &Consulta,
        limite: LimiteBusqueda,
    ) -> impl Future<Output = Result<Vec<FragmentoEncontrado>, ErrorAlmacen>> + Send;
}

/// Marcar una fuente como ya usada por una marca.
pub trait GuardarUsoFuente: Send + Sync {
    /// Anota que `marca` usó el documento. Repetirlo no cambia nada; un documento que no existe o es de otra empresa no es
    /// error.
    fn marcar_usada(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        documento: Uuid,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}
