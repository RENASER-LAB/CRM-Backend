//! El permiso de cada caso de uso de campañas: la empresa existe (activa para escribir), el actor tiene el permiso y ve la marca
//! de la campaña (la de su producto, que viene de ventas). Cada negación queda en las trazas con [`Acceso::registrar`].

use crate::ports::{ConsultaEmpresa, EstadoEmpresa, LeerMarcasVisibles, LeerProductos};
use crate::use_cases::error::ErrorDeCampanas;
use kernel::{Acceso, Actor, EmpresaId, MarcaId, MarcasVisibles, Permiso};
use uuid::Uuid;

/// Solo los cambios devuelven la ficha. Pedir el enlace firmado conserva su permiso propio.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Uso {
    Consulta,
    Cambio,
    EnlaceDePrueba,
}

/// Decide el acceso a la empresa y devuelve las marcas que ve el actor.
pub(crate) async fn decidir(
    empresas: &impl ConsultaEmpresa,
    marcas: &impl LeerMarcasVisibles,
    actor: &Actor,
    empresa: EmpresaId,
    permiso: Permiso,
    uso: Uso,
) -> Result<MarcasVisibles, ErrorDeCampanas> {
    let estado = empresas.estado(empresa).await?.ok_or(ErrorDeCampanas::NoExiste)?;
    let activa = estado == EstadoEmpresa::Activa;
    match actor
        .puede(empresa, permiso, activa)
        .registrar(actor, Some(empresa))
    {
        Acceso::Oculto => return Err(ErrorDeCampanas::NoExiste),
        Acceso::SinPermiso => return Err(ErrorDeCampanas::SinPermiso),
        Acceso::Permitido if uso != Uso::Consulta && !activa => {
            return Err(ErrorDeCampanas::EmpresaSuspendida);
        }
        Acceso::Permitido => {}
    }
    // El handler devuelve la ficha tras confirmar la escritura. Un 403 tiene que ocurrir antes de guardar.
    if uso == Uso::Cambio {
        match actor
            .puede(empresa, Permiso::CampanasVer, activa)
            .registrar(actor, Some(empresa))
        {
            Acceso::Oculto => return Err(ErrorDeCampanas::NoExiste),
            Acceso::SinPermiso => return Err(ErrorDeCampanas::SinPermiso),
            Acceso::Permitido => {}
        }
    }
    match MarcasVisibles::de_actor(actor, empresa) {
        Ok(m) => Ok(m),
        Err(usuario) => Ok(marcas.marcas_visibles(empresa, usuario).await?),
    }
}

/// La marca del producto, que tiene que existir en la empresa y ser una que el actor ve (si no, «no existe»).
pub(crate) async fn marca_visible(
    productos: &impl LeerProductos,
    visibles: &MarcasVisibles,
    empresa: EmpresaId,
    producto: Uuid,
) -> Result<MarcaId, ErrorDeCampanas> {
    productos
        .marcas_de(empresa, &[producto])
        .await?
        .into_iter()
        .find(|(p, m)| *p == producto && visibles.permite(*m))
        .map(|(_, m)| m)
        .ok_or(ErrorDeCampanas::NoExiste)
}
