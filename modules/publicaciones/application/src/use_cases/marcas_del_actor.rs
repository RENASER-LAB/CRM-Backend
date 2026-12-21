//! Qué marcas ve quien hace el pedido (spec 019). La usan [`super::PedirPublicacion`] y las consultas de publicaciones para
//! ocultar (404) lo que tiene una marca que la persona no ve.

use crate::ports::outbound::LeerMarcasVisibles;
use kernel::{Actor, EmpresaId, ErrorAlmacen, MarcasVisibles};

/// Las marcas que ve el actor en la empresa: lo que ya dice [`MarcasVisibles::de_actor`] (el admin-plataforma ve todas; quien no
/// tiene persona, ninguna) o, para una persona, lo que responde [`LeerMarcasVisibles::marcas_visibles`] (todas, o solo las que le
/// asignaron y siguen activas). Se llama después de comprobar el permiso: no decide si puede ver publicaciones, solo de qué marcas.
pub(super) async fn marcas_del_actor(
    visibles: &impl LeerMarcasVisibles,
    actor: &Actor,
    empresa: EmpresaId,
) -> Result<MarcasVisibles, ErrorAlmacen> {
    match MarcasVisibles::de_actor(actor, empresa) {
        Ok(marcas) => Ok(marcas),
        Err(usuario) => visibles.marcas_visibles(empresa, usuario).await,
    }
}
