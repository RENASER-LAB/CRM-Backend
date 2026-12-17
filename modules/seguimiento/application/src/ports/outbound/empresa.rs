//! Puerto de salida compartido por los dos lados: preguntar por una empresa a otro módulo, sin depender de él (DIP).

use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use std::future::Future;

/// Estado de una empresa visto desde seguimiento. Lo trae un adaptador que le pregunta al módulo de empresas por su API.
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
    /// La zona horaria de la empresa con que se cuenta «hoy»; si la empresa no existe o no tiene, [`ZONA_POR_DEFECTO`].
    fn zona_horaria(&self, empresa: EmpresaId) -> impl Future<Output = Result<String, ErrorAlmacen>> + Send;
}

/// Preguntar si una marca es de una empresa, sin depender del módulo de empresas (DIP). Es una lectura de otro módulo: la usan «crear
/// oportunidad» y el registro desde una landing para responder 422 `marca_id` con un mensaje claro y antes de guardar nada, en vez de
/// esperar a la clave foránea de la base (`oportunidades_marca`, `leads_marca`), que queda como última defensa.
pub trait ConsultaMarca: Send + Sync {
    /// `true` si la marca existe en esa empresa (activa o archivada); una marca de otra empresa o inexistente es `false`.
    fn existe(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
    ) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
}

/// La zona con que se cuenta «hoy» cuando la empresa no dice otra (la del diseño: `empresas.zona_horaria` nace así).
/// Repite `ZonaHoraria::POR_DEFECTO` de `empresas-domain`: `empresas-api` no la exporta y este módulo no puede depender del
/// dominio de otro (arquitectura §3). Si `empresas-api` la publica algún día, se usa esa y se borra esta.
pub const ZONA_POR_DEFECTO: &str = "America/Lima";
