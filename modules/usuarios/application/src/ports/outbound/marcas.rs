//! Puerto de salida: saber cuáles marcas de una empresa están activas, sin depender del módulo de empresas (DIP). Lo
//! implementa un adaptador que le pregunta a `empresas-api`. Lo usan
//! [`crate::use_cases::ServicioComandosMarcasDePersona`] (solo se asignan marcas activas) y
//! [`crate::use_cases::ServicioConsultasUsuarios`] (una marca archivada no cuenta como visible).

use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use std::future::Future;

/// Preguntar por las marcas de una empresa a otro módulo.
pub trait ConsultaMarcasDeEmpresa: Send + Sync {
    /// Los ids de las marcas activas de la empresa. Las archivadas y las de otra empresa no salen.
    fn activas(&self, empresa: EmpresaId) -> impl Future<Output = Result<Vec<MarcaId>, ErrorAlmacen>> + Send;
}

/// Una empresa sin marcas activas, mientras nadie le diga cuáles son: lo que usa [`crate::ServicioConsultasUsuarios`]
/// hasta que se le da una consulta real con `con_marcas`. Se niega por defecto: quien tiene marcas asignadas no ve
/// ninguna.
#[derive(Debug, Clone, Copy, Default)]
pub struct SinMarcasActivas;

impl ConsultaMarcasDeEmpresa for SinMarcasActivas {
    /// Ninguna.
    async fn activas(&self, _: EmpresaId) -> Result<Vec<MarcaId>, ErrorAlmacen> {
        Ok(Vec::new())
    }
}
