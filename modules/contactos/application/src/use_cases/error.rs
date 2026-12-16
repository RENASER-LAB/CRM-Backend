//! El error que comparten los dos lados.

use contactos_domain::ErrorDato;
use kernel::ErrorAlmacen;

/// Por qué falló un caso de uso de contactos.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorContactos {
    #[error(transparent)]
    DatoInvalido(#[from] ErrorDato),
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    #[error("la empresa está suspendida")]
    EmpresaSuspendida,
    #[error("el contacto no existe en la empresa")]
    NoExiste,
    #[error("ya hay un contacto con ese teléfono, correo o id de WhatsApp")]
    IdentidadRepetida,
    #[error("ya hay un contacto con ese documento")]
    DocumentoRepetido,
    #[error("el contacto cambió desde que se leyó")]
    ConflictoVersion,
    #[error("esa identidad no es del contacto")]
    IdentidadNoExiste,
    #[error("un contacto necesita al menos una identidad")]
    UltimaIdentidad,
    #[error("el actor no tiene permiso")]
    SinPermiso,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}
