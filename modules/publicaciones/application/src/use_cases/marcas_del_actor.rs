//! Qué marcas ve quien hace el pedido (spec 019). La usan [`super::PedirPublicacion`] y las consultas de publicaciones para
//! ocultar (404) lo que tiene una marca que la persona no ve.

use crate::ports::outbound::LeerMarcasVisibles;
use kernel::{Actor, EmpresaId, ErrorAlmacen, MarcasVisibles};

/// Las marcas que ve el actor en la empresa: el admin-plataforma ve todas (puede todo, como en [`Actor::puede`]); una
/// persona, las que dice [`LeerMarcasVisibles::marcas_visibles`] (todas, o solo las que le asignaron); un actor sin persona
/// enlazada y sin ser admin-plataforma, ninguna. Se llama después de comprobar el permiso: no decide si puede ver
/// publicaciones, solo de qué marcas.
pub(super) async fn marcas_del_actor(
    visibles: &impl LeerMarcasVisibles,
    actor: &Actor,
    empresa: EmpresaId,
) -> Result<MarcasVisibles, ErrorAlmacen> {
    if actor.admin_plataforma {
        return Ok(MarcasVisibles::Todas);
    }
    match actor.usuario {
        Some(usuario) => visibles.marcas_visibles(empresa, usuario).await,
        None => Ok(MarcasVisibles::Solo(Vec::new())),
    }
}
