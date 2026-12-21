//! Lo que comparten comandos y consultas para decidir el acceso: que la empresa exista y esté activa, que el actor tenga el
//! permiso y qué marcas ve (spec 019). Anota las negaciones con [`Acceso::registrar`]. Lo usan `comandos` y `consultas`.

use crate::ports::inbound::ErrorStudios;
use crate::ports::outbound::{EstadoDeEmpresa, LeerMarcasVisibles};
use kernel::{Acceso, Actor, EmpresaId, MarcaId, MarcasVisibles, Permiso};

/// Comprueba empresa y permiso. Quien no es de la empresa la ve inexistente; quien lo es sin el permiso, `SinPermiso`.
pub(super) async fn exigir(
    empresas: &impl EstadoDeEmpresa,
    actor: &Actor,
    empresa: EmpresaId,
    permiso: Permiso,
) -> Result<(), ErrorStudios> {
    let activa = empresas.esta_activa(empresa).await?.ok_or(ErrorStudios::Oculto)?;
    match actor
        .puede(empresa, permiso, activa)
        .registrar(actor, Some(empresa))
    {
        Acceso::Permitido => Ok(()),
        Acceso::SinPermiso => Err(ErrorStudios::SinPermiso),
        Acceso::Oculto => Err(ErrorStudios::Oculto),
    }
}

/// Las marcas que ve el actor: las de su rol ([`MarcasVisibles::de_actor`]) o las que responde [`LeerMarcasVisibles`].
pub(super) async fn marcas_del_actor(
    visibles: &impl LeerMarcasVisibles,
    actor: &Actor,
    empresa: EmpresaId,
) -> Result<MarcasVisibles, ErrorStudios> {
    match MarcasVisibles::de_actor(actor, empresa) {
        Ok(m) => Ok(m),
        Err(usuario) => Ok(visibles.marcas_visibles(empresa, usuario).await?),
    }
}

/// La marca que el actor ve; si no la ve, `NoExiste` (404, no 403: lo ajeno no se revela).
pub(super) fn exigir_marca(marcas: &MarcasVisibles, marca: MarcaId) -> Result<(), ErrorStudios> {
    if marcas.permite(marca) {
        Ok(())
    } else {
        Err(ErrorStudios::NoExiste)
    }
}
