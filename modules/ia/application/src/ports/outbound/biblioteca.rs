//! Puertos de salida de la biblioteca, partidos por intención (ISP, CQRS ligero): leer buscando por texto completo
//! (consulta) y marcar un fragmento como usado (comando). Los implementa `ia-outbound`; en las pruebas, dobles con el mismo
//! contrato (LSP).

use ia_api::FragmentoEncontrado;
use ia_domain::{Consulta, LimiteBusqueda};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use std::future::Future;
use uuid::Uuid;

/// Buscar en la biblioteca.
pub trait LeerBiblioteca: Send + Sync {
    /// Los fragmentos de documentos listos de la empresa que responden a `consulta`, sin los ya usados, del más al menos
    /// relevante. Con `marca`: primero los documentos de esa marca y luego los comunes; sin `marca`, todos. Hasta `limite`.
    fn buscar(
        &self,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
        consulta: &Consulta,
        limite: LimiteBusqueda,
    ) -> impl Future<Output = Result<Vec<FragmentoEncontrado>, ErrorAlmacen>> + Send;
}

/// Marcar un fragmento como ya usado.
pub trait GuardarUsoFragmento: Send + Sync {
    /// Pone la hora de uso al fragmento si no la tenía. Repetirlo no cambia nada; uno que no existe o es de otra empresa
    /// no es error.
    fn marcar_usado(
        &self,
        empresa: EmpresaId,
        documento: Uuid,
        orden: i32,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}
