//! Los errores de los casos de uso de anuncios, que el adaptador HTTP traduce.

use anuncios_domain::ErrorDato;
use kernel::ErrorAlmacen;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorAnuncios {
    #[error(transparent)]
    Dato(#[from] ErrorDato),
    /// La empresa, la cuenta, la marca o el recurso no existe (o es ajeno): 404 sin revelar cuál.
    #[error("no existe")]
    NoExiste,
    #[error("sin permiso")]
    SinPermiso,
    #[error("la empresa está suspendida")]
    EmpresaSuspendida,
    /// Ya hay una cuenta o un Pixel con ese id.
    #[error("ya existe")]
    Repetido,
    /// El Pixel que se nombra no es un `pixel_meta` de la empresa.
    #[error("el Pixel no es de la empresa")]
    PixelInvalido,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

impl From<crate::ports::ErrorGuardar> for ErrorAnuncios {
    fn from(e: crate::ports::ErrorGuardar) -> Self {
        match e {
            crate::ports::ErrorGuardar::Repetido => Self::Repetido,
            crate::ports::ErrorGuardar::NoExiste => Self::NoExiste,
            crate::ports::ErrorGuardar::Almacen(a) => Self::Almacen(a),
        }
    }
}
