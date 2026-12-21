//! Los errores de los casos de uso de campañas, que el adaptador HTTP traduce.

use crate::ports::{ErrorArchivo, ErrorGuardar};
use campanas_domain::ErrorCampanas;
use kernel::ErrorAlmacen;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorDeCampanas {
    /// Una regla del dominio (dato inválido, campaña publicada, paso fuera de orden, falta para publicar…).
    #[error(transparent)]
    Regla(#[from] ErrorCampanas),
    /// La empresa, la campaña o lo que nombra no existe (o es ajeno): 404 sin decir cuál.
    #[error("no existe")]
    NoExiste,
    #[error("sin permiso")]
    SinPermiso,
    #[error("la empresa está suspendida")]
    EmpresaSuspendida,
    /// La versión es vieja (409 `conflicto_version`).
    #[error("versión vieja")]
    Version,
    #[error("la dirección ya es de otra landing")]
    DireccionRepetida,
    /// La página subida no sirve (tipo, vacía o grande).
    #[error("la página no sirve: {0}")]
    PaginaInvalida(String),
    #[error("{0}")]
    Aprobacion(String),
    /// Una comprobación que el CRM no puede marcar todavía, con el motivo en palabras simples.
    #[error("{0}")]
    NoSePuedeComprobar(&'static str),
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

impl From<ErrorGuardar> for ErrorDeCampanas {
    fn from(e: ErrorGuardar) -> Self {
        match e {
            ErrorGuardar::CodigoRepetido => {
                Self::Almacen(ErrorAlmacen::Interno("código público repetido".into()))
            }
            ErrorGuardar::NoExiste(_) => Self::NoExiste,
            ErrorGuardar::Version => Self::Version,
            ErrorGuardar::Regla(r) => Self::Regla(r),
            ErrorGuardar::DireccionRepetida => Self::DireccionRepetida,
            ErrorGuardar::Almacen(a) => Self::Almacen(a),
        }
    }
}

impl From<ErrorArchivo> for ErrorDeCampanas {
    fn from(e: ErrorArchivo) -> Self {
        match e {
            ErrorArchivo::Invalido(m) => Self::PaginaInvalida(m),
            ErrorArchivo::Almacen(a) => Self::Almacen(a),
        }
    }
}
