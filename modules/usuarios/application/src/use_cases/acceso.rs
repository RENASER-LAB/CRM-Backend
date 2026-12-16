//! Lo que comparten los dos lados para decidir el acceso: el estado de la empresa, que viene de la API del módulo de
//! empresas, y la comprobación de permiso de los comandos.

use super::error::ErrorUsuarios;
use crate::ports::outbound::{ConsultaEmpresa, EstadoEmpresa};
use kernel::{Acceso, Actor, EmpresaId, Permiso};

/// El estado de la empresa, que tiene que existir (si no, 404). Solo lee, con [`ConsultaEmpresa::estado`]. La usan
/// `para_leer` (consultas) y [`exigir_manejar`] (comandos).
pub(super) async fn estado_empresa(
    empresas: &impl ConsultaEmpresa,
    empresa: EmpresaId,
) -> Result<EstadoEmpresa, ErrorUsuarios> {
    empresas
        .estado(empresa)
        .await?
        .ok_or(ErrorUsuarios::EmpresaNoExiste)
}

/// Para cambiar algo: el actor tiene el `permiso` ([`Actor::puede`]) y la empresa está activa. Otro miembro recibe «sin
/// permiso»; quien no la ve, «no existe»; una empresa suspendida no admite cambios. Cada negación queda en las trazas con
/// [`Acceso::registrar`]. La usan los comandos de personas y roles y el de asignar marcas.
pub(super) async fn exigir_manejar(
    empresas: &impl ConsultaEmpresa,
    actor: &Actor,
    empresa: EmpresaId,
    permiso: Permiso,
) -> Result<(), ErrorUsuarios> {
    let estado = estado_empresa(empresas, empresa).await?;
    match actor
        .puede(empresa, permiso, estado == EstadoEmpresa::Activa)
        .registrar(actor, Some(empresa))
    {
        Acceso::Oculto => Err(ErrorUsuarios::EmpresaNoExiste),
        Acceso::SinPermiso => Err(ErrorUsuarios::SinPermiso),
        Acceso::Permitido if estado == EstadoEmpresa::Suspendida => Err(ErrorUsuarios::EmpresaSuspendida),
        Acceso::Permitido => Ok(()),
    }
}
