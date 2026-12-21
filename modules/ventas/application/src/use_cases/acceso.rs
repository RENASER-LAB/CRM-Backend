//! Lo que comparten los casos de uso para decidir el acceso: el estado de la empresa (de la API de empresas) y el permiso del
//! actor.

use super::error::ErrorServicioVentas;
use crate::ports::outbound::{ConsultaEmpresa, EstadoEmpresa, LeerMarcasVisibles};
use kernel::{Acceso, Actor, EmpresaId, MarcaId, MarcasVisibles, Permiso, UsuarioId};

/// Decide si el actor puede hacer lo que pide `permiso` en la empresa; `escribe` es `true` en los comandos (una empresa suspendida
/// se puede leer, pero no cambiar). Un miembro sin el permiso recibe «sin permiso»; quien no
/// ve la empresa (ajena, o empresa o membresía suspendida), «no existe». Cada negación queda en las trazas con
/// [`Acceso::registrar`]. Una empresa suspendida se puede leer, pero no cambiar. La usan todos los comandos.
pub(super) async fn decidir(
    empresas: &impl ConsultaEmpresa,
    actor: &Actor,
    empresa: EmpresaId,
    permiso: Permiso,
    escribe: bool,
) -> Result<(), ErrorServicioVentas> {
    let estado = estado_empresa(empresas, empresa).await?;
    let activa = estado == EstadoEmpresa::Activa;
    match actor
        .puede(empresa, permiso, activa)
        .registrar(actor, Some(empresa))
    {
        Acceso::Oculto => Err(ErrorServicioVentas::EmpresaNoExiste),
        Acceso::SinPermiso => Err(ErrorServicioVentas::SinPermiso),
        Acceso::Permitido if escribe && !activa => Err(ErrorServicioVentas::EmpresaSuspendida),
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

/// Las marcas que ve el actor: las que ya se saben por el actor ([`MarcasVisibles::de_actor`]) o, si hay que preguntar, las que
/// dice el módulo de usuarios por su API. La usan comandos y consultas para ocultar (404) lo de una marca que no se ve.
pub(super) async fn marcas_del_actor(
    marcas: &impl LeerMarcasVisibles,
    actor: &Actor,
    empresa: EmpresaId,
) -> Result<MarcasVisibles, ErrorServicioVentas> {
    match MarcasVisibles::de_actor(actor, empresa) {
        Ok(todas_o_ninguna) => Ok(todas_o_ninguna),
        Err(usuario) => Ok(marcas.marcas_visibles(empresa, usuario).await?),
    }
}

/// ¿Se ven TODAS esas marcas? Un pedido de varios productos solo se ve si se ven las marcas de todos.
pub(super) fn se_ven(visibles: &MarcasVisibles, marcas: &[MarcaId]) -> bool {
    marcas.iter().all(|m| visibles.permite(*m))
}
