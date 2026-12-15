//! El error que comparten los dos lados.

use kernel::ErrorAlmacen;
use seguimiento_domain::ErrorDato;

/// Por qué falló un caso de uso de seguimiento.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorSeguimiento {
    #[error(transparent)]
    DatoInvalido(#[from] ErrorDato),
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    #[error("la empresa está suspendida")]
    EmpresaSuspendida,
    /// La oportunidad o la tarea no existe en la empresa, o es de otro asesor y quien pide no ve todo.
    #[error("no existe")]
    NoExiste,
    #[error("la oportunidad cambió desde que se leyó")]
    ConflictoVersion,
    #[error("el actor no tiene permiso")]
    SinPermiso,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}
