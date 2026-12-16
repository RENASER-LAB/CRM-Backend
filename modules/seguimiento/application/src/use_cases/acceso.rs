//! Lo que comparten los dos lados para decidir el acceso: el estado de la empresa (que viene de la API del módulo de
//! empresas), el permiso del actor y su alcance.

use super::error::ErrorSeguimiento;
use crate::alcance::Alcance;
use crate::ports::outbound::{ConsultaEmpresa, EstadoEmpresa};
use kernel::{Acceso, Actor, EmpresaId, Permiso};

/// El estado de la empresa, que tiene que existir (si no, 404). Solo lee, con [`ConsultaEmpresa::estado`]. La usan los dos
/// lados.
pub(super) async fn estado_empresa(
    empresas: &impl ConsultaEmpresa,
    empresa: EmpresaId,
) -> Result<EstadoEmpresa, ErrorSeguimiento> {
    empresas
        .estado(empresa)
        .await?
        .ok_or(ErrorSeguimiento::EmpresaNoExiste)
}

/// Decide si el actor puede hacer lo que pide `permiso` en la empresa y devuelve su [`Alcance`]. Un miembro sin el permiso
/// recibe «sin permiso»; quien no ve la empresa (ajena, o empresa o membresía suspendida), «no existe». Cada negación queda
/// en las trazas con [`Acceso::registrar`]. `escribe` es `true` en los comandos: una empresa suspendida se puede leer, pero no
/// cambiar. El alcance es `Todo` con `seguimiento:ver_todo` (o admin-plataforma) y, si no, la persona; sin persona no hay nada
/// que ver.
pub(super) async fn decidir(
    empresas: &impl ConsultaEmpresa,
    actor: &Actor,
    empresa: EmpresaId,
    permiso: Permiso,
    escribe: bool,
) -> Result<Alcance, ErrorSeguimiento> {
    let estado = estado_empresa(empresas, empresa).await?;
    let activa = estado == EstadoEmpresa::Activa;
    match actor
        .puede(empresa, permiso, activa)
        .registrar(actor, Some(empresa))
    {
        Acceso::Oculto => return Err(ErrorSeguimiento::EmpresaNoExiste),
        Acceso::SinPermiso => return Err(ErrorSeguimiento::SinPermiso),
        Acceso::Permitido if escribe && !activa => return Err(ErrorSeguimiento::EmpresaSuspendida),
        Acceso::Permitido => {}
    }
    // Preguntar por `ver_todo` no es una negación: quien no lo tiene solo ve lo suyo, así que no se registra.
    if actor.puede(empresa, Permiso::SeguimientoVerTodo, activa) == Acceso::Permitido {
        return Ok(Alcance::Todo);
    }
    actor
        .usuario
        .map(Alcance::Propio)
        .ok_or(ErrorSeguimiento::SinPermiso)
}
