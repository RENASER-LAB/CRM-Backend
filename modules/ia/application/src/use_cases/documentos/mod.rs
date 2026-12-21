//! Los documentos de la biblioteca de IA (spec 025): comandos (subir, roles, archivar, reactivar, reintentar) y consultas
//! (listar y ver), cada lado con sus puertos (CQRS ligero). El permiso se decide con [`kernel::Actor::puede`].

mod comandos;
mod consultas;
mod error;

pub use comandos::ServicioComandosDocumentos;
pub use consultas::ServicioConsultasDocumentos;
pub use error::{DatoInvalido, ErrorDocumentos};

use crate::ports::outbound::EmpresasDeDocumentos;
use kernel::{Acceso, Actor, EmpresaId, Permiso};

/// El acceso del actor con `permiso` en la empresa, que tiene que existir. Devuelve si está activa. A quien no la ve, «no
/// existe»; a un miembro sin el permiso, «sin permiso». Cada negación queda en las trazas ([`Acceso::registrar`]). La usan
/// los dos lados.
pub(super) async fn exigir_permiso(
    empresas: &impl EmpresasDeDocumentos,
    actor: &Actor,
    empresa: EmpresaId,
    permiso: Permiso,
) -> Result<bool, ErrorDocumentos> {
    let activa = empresas
        .activa(empresa)
        .await?
        .ok_or(ErrorDocumentos::EmpresaNoExiste)?;
    match actor
        .puede(empresa, permiso, activa)
        .registrar(actor, Some(empresa))
    {
        Acceso::Permitido => Ok(activa),
        Acceso::SinPermiso => Err(ErrorDocumentos::SinPermiso),
        Acceso::Oculto => Err(ErrorDocumentos::EmpresaNoExiste),
    }
}
