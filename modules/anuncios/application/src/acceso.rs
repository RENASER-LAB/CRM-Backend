//! El permiso de cada caso de uso: la empresa existe y está activa (para escribir), el actor tiene el permiso y, si hay marca,
//! la ve. Cada negación queda en las trazas con [`Acceso::registrar`]. Lo usan comandos y consultas.

use crate::ports::{ConsultaEmpresa, EstadoEmpresa, LeerMarcasVisibles};
use crate::use_cases::error::ErrorAnuncios;
use kernel::{Acceso, Actor, EmpresaId, MarcaId, MarcasVisibles, Permiso};

/// Decide el acceso; con `marca`, además, que la persona la vea (si no, «no existe»).
pub(crate) async fn decidir(
    empresas: &impl ConsultaEmpresa,
    marcas: &impl LeerMarcasVisibles,
    actor: &Actor,
    empresa: EmpresaId,
    permiso: Permiso,
    escribe: bool,
    marca: Option<MarcaId>,
) -> Result<(), ErrorAnuncios> {
    let estado = empresas.estado(empresa).await?.ok_or(ErrorAnuncios::NoExiste)?;
    let activa = estado == EstadoEmpresa::Activa;
    match actor
        .puede(empresa, permiso, activa)
        .registrar(actor, Some(empresa))
    {
        Acceso::Oculto => return Err(ErrorAnuncios::NoExiste),
        Acceso::SinPermiso => return Err(ErrorAnuncios::SinPermiso),
        Acceso::Permitido if escribe && !activa => return Err(ErrorAnuncios::EmpresaSuspendida),
        Acceso::Permitido => {}
    }
    let Some(marca) = marca else { return Ok(()) };
    let visibles = match MarcasVisibles::de_actor(actor, empresa) {
        Ok(m) => m,
        Err(usuario) => marcas.marcas_visibles(empresa, usuario).await?,
    };
    if visibles.permite(marca) {
        Ok(())
    } else {
        Err(ErrorAnuncios::NoExiste)
    }
}
