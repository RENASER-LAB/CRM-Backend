//! Selección autorizada de videos y referencias de ensayo para páginas de una marca.
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use std::future::Future;
use uuid::Uuid;

pub struct Medios {
    pub ponentes: Vec<crate::Ponente>,
    pub videos: Vec<(Uuid, Uuid)>,
    pub referencias: Vec<String>,
}

pub trait LeerMedios: Send + Sync {
    /// La lista de videos conserva el orden y las referencias excluyen permisos vencidos.
    fn medios(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        videos: &[Uuid],
        ponentes: &[Uuid],
    ) -> impl Future<Output = Result<Medios, ErrorAlmacen>> + Send;
}
