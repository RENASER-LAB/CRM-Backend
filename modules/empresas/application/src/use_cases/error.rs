//! Lo que comparten los dos lados: el error de los casos de uso y cómo se traduce una negación de acceso.

use empresas_domain::ErrorDato;
use kernel::{Acceso, Actor, EmpresaId, ErrorAlmacen};

/// Por qué falló un caso de uso de empresas. El adaptador HTTP lo traduce a su código.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorEmpresas {
    #[error(transparent)]
    DatoInvalido(#[from] ErrorDato),
    #[error("la empresa no existe")]
    NoExiste,
    #[error("ya hay una empresa con ese slug")]
    SlugRepetido,
    #[error("ya hay una empresa con ese RUC")]
    RucRepetido,
    #[error("la empresa cambió desde que se leyó")]
    ConflictoVersion,
    #[error("la empresa está suspendida")]
    EmpresaSuspendida,
    #[error("la marca no existe")]
    MarcaNoExiste,
    #[error("ya hay una marca con ese nombre en la empresa")]
    MarcaRepetida,
    #[error("la marca cambió desde que se leyó")]
    MarcaConflictoVersion,
    #[error("el actor no tiene permiso")]
    SinPermiso,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// «Sin permiso» u «oculta» (404) si la regla no lo permite; la negación queda en las trazas con [`Acceso::registrar`].
/// La usan los comandos y las consultas: la autorización es la misma en los dos lados.
pub(crate) fn exigir(acceso: Acceso, actor: &Actor, empresa: Option<EmpresaId>) -> Result<(), ErrorEmpresas> {
    match acceso.registrar(actor, empresa) {
        Acceso::Permitido => Ok(()),
        Acceso::SinPermiso => Err(ErrorEmpresas::SinPermiso),
        Acceso::Oculto => Err(ErrorEmpresas::NoExiste),
    }
}
