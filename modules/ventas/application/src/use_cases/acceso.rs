//! Lo que comparten los casos de uso para decidir el acceso: el estado de la empresa (de la API de empresas) y el permiso del
//! actor.

use super::error::ErrorServicioVentas;
use crate::ports::outbound::{ConsultaEmpresa, EstadoEmpresa};
use kernel::{Acceso, Actor, EmpresaId, Permiso, UsuarioId};

/// Decide si el actor puede hacer lo que pide `permiso` en la empresa. Un miembro sin el permiso recibe «sin permiso»; quien no
/// ve la empresa (ajena, o empresa o membresía suspendida), «no existe». Cada negación queda en las trazas con
/// [`Acceso::registrar`]. Una empresa suspendida se puede leer, pero no cambiar. La usan todos los comandos.
pub(super) async fn decidir(
    empresas: &impl ConsultaEmpresa,
    actor: &Actor,
    empresa: EmpresaId,
    permiso: Permiso,
) -> Result<(), ErrorServicioVentas> {
    let estado = estado_empresa(empresas, empresa).await?;
    let activa = estado == EstadoEmpresa::Activa;
    match actor
        .puede(empresa, permiso, activa)
        .registrar(actor, Some(empresa))
    {
        Acceso::Oculto => Err(ErrorServicioVentas::EmpresaNoExiste),
        Acceso::SinPermiso => Err(ErrorServicioVentas::SinPermiso),
        Acceso::Permitido if !activa => Err(ErrorServicioVentas::EmpresaSuspendida),
        Acceso::Permitido => Ok(()),
    }
}

/// El estado de la empresa, que tiene que existir. La usan [`decidir`] y las operaciones de la API sin actor.
pub(super) async fn estado_empresa(
    empresas: &impl ConsultaEmpresa,
    empresa: EmpresaId,
) -> Result<EstadoEmpresa, ErrorServicioVentas> {
    empresas
        .estado(empresa)
        .await?
        .ok_or(ErrorServicioVentas::EmpresaNoExiste)
}

/// La persona del actor si tiene membresía activa en la empresa: las columnas «quién lo hizo» son claves foráneas a
/// `usuarios.membresias`, así que un admin-plataforma sin membresía ahí no puede figurar. `None` en ese caso.
pub(super) fn persona_del_equipo(actor: &Actor, empresa: EmpresaId) -> Option<UsuarioId> {
    let es_miembro = actor.membresias.iter().any(|m| m.empresa == empresa && m.activa);
    actor.usuario.filter(|_| es_miembro)
}
