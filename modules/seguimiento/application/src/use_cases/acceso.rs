//! Lo que comparten los dos lados para decidir el acceso: el estado de la empresa (que viene de la API del módulo de
//! empresas), el permiso del actor, su alcance y las marcas que ve (spec 028).

use super::error::ErrorSeguimiento;
use crate::alcance::Alcance;
use crate::ports::outbound::{ConsultaEmpresa, EstadoEmpresa, LeerMarcasVisibles};
use kernel::{Acceso, Actor, EmpresaId, MarcasVisibles, Permiso, UsuarioId};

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

/// Las marcas que ve el actor en la empresa: lo que ya dice [`MarcasVisibles::de_actor`] (el admin-plataforma ve todas; quien no
/// tiene persona, ninguna) o, para una persona, lo que responde [`LeerMarcasVisibles::marcas_visibles`] (todas, o solo las que le
/// asignaron y siguen activas). Se llama después de [`decidir`]: no decide si puede ver seguimiento, solo de qué marcas. Las
/// consultas y los comandos las pasan a los puertos, que filtran dentro del SQL.
pub(super) async fn marcas_del_actor(
    visibles: &impl LeerMarcasVisibles,
    actor: &Actor,
    empresa: EmpresaId,
) -> Result<MarcasVisibles, ErrorSeguimiento> {
    match MarcasVisibles::de_actor(actor, empresa) {
        Ok(marcas) => Ok(marcas),
        Err(usuario) => Ok(visibles.marcas_visibles(empresa, usuario).await?),
    }
}

/// Las marcas que ve el asesor al que se asigna una oportunidad: sin asesor, `Todas` (no hay a quién filtrar); si es el propio
/// actor y no es admin-plataforma, las que ya se leyeron (`del_actor`, sin otro viaje); si no, lo que responde
/// [`LeerMarcasVisibles::marcas_visibles`] de esa persona. La usa `cambiar_asesor` (028-R7) y viaja en el cambio para que el
/// almacén la compare con la marca de la oportunidad.
pub(super) async fn marcas_del_asesor(
    visibles: &impl LeerMarcasVisibles,
    actor: &Actor,
    empresa: EmpresaId,
    asesor: Option<UsuarioId>,
    del_actor: &MarcasVisibles,
) -> Result<MarcasVisibles, ErrorSeguimiento> {
    Ok(match asesor {
        None => MarcasVisibles::Todas,
        Some(a) if actor.usuario == Some(a) && !actor.admin_plataforma => del_actor.clone(),
        Some(a) => visibles.marcas_visibles(empresa, a).await?,
    })
}
