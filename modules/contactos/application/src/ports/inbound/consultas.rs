//! Puerto de entrada de las consultas: lo que solo lee contactos y devuelve vistas.

use crate::use_cases::ErrorContactos;
use crate::vista::{ContactoItem, ContactoVista};
use kernel::{Actor, ContactoId, EmpresaId, Limite, Pagina};
use std::future::Future;

/// Cómo buscar y paginar los contactos de una empresa.
#[derive(Debug, Clone)]
pub struct FiltroContactos {
    pub q: Option<String>,
    pub despues: Option<ContactoId>,
    pub limite: Limite,
}

/// Todo lo que lee de los contactos de una empresa, siempre en nombre de un [`Actor`] cuyo permiso decide el caso de uso
/// (ARCH-02). Lo implementa [`crate::ServicioConsultasContactos`] y lo llaman los `GET` del adaptador HTTP.
pub trait ConsultasContactos: Send + Sync {
    fn listar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        filtro: FiltroContactos,
    ) -> impl Future<Output = Result<Pagina<ContactoItem, ContactoId>, ErrorContactos>> + Send;
    fn ver(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        contacto: ContactoId,
    ) -> impl Future<Output = Result<ContactoVista, ErrorContactos>> + Send;
}
