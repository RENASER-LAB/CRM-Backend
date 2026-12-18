//! Puerto de salida de los dos lados: preguntar por una empresa a otro módulo, sin depender de él (DIP).

use kernel::{EmpresaId, ErrorAlmacen};
use std::future::Future;

/// Estado de una empresa visto desde ventas. Lo trae un adaptador que le pregunta al módulo de empresas por su API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoEmpresa {
    Activa,
    Suspendida,
}

/// Preguntar por una empresa sin depender de su módulo (DIP). Es una lectura de otro módulo: la usan comandos y consultas.
pub trait ConsultaEmpresa: Send + Sync {
    /// Si la empresa está activa o suspendida, o `None` si no existe; los comandos exigen que esté activa.
    fn estado(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Option<EstadoEmpresa>, ErrorAlmacen>> + Send;
}
