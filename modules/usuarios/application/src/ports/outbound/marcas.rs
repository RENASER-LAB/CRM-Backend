//! Puerto de salida de comandos: saber cuáles marcas de una empresa se pueden asignar, sin depender del módulo de empresas
//! (DIP). Lo implementa un adaptador que le pregunta a `empresas-api`; lo usa [`crate::use_cases::ServicioComandosMarcasDePersona`].

use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use std::future::Future;

/// Preguntar por las marcas de una empresa a otro módulo.
pub trait ConsultaMarcasDeEmpresa: Send + Sync {
    /// Los ids de las marcas activas de la empresa. Las archivadas y las de otra empresa no salen: no se asignan.
    fn activas(&self, empresa: EmpresaId) -> impl Future<Output = Result<Vec<MarcaId>, ErrorAlmacen>> + Send;
}
