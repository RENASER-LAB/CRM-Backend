//! El error que comparten los comandos y las consultas de eventos.

use crate::ports::outbound::ErrorGuardar;
use eventos_domain::{ErrorEventos, MomentoRecordatorio};
use kernel::ErrorAlmacen;

/// Por qué falló un caso de uso de eventos. El adaptador de entrada lo traduce a HTTP sin exponer detalles internos; `NoExiste`
/// cubre también lo de otra empresa o de una marca que la persona no ve (404).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorDeEventos {
    /// Una regla del dominio no se cumplió (dato inválido, transición no permitida, etc.).
    #[error(transparent)]
    Regla(#[from] ErrorEventos),
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    #[error("la empresa está suspendida")]
    EmpresaSuspendida,
    #[error("no existe")]
    NoExiste,
    #[error("el actor no tiene permiso")]
    SinPermiso,
    #[error("no hay cupos libres")]
    SinCupo,
    #[error("el contacto ya está inscrito en esa fecha")]
    YaInscrito,
    #[error("el contacto ya está en la lista de espera")]
    YaEnEspera,
    /// Otro cambio llegó antes: hay que volver a leer.
    #[error("cambió desde que se leyó")]
    Conflicto,
    /// La empresa no tiene plantilla de WhatsApp para ese recordatorio, y sin ella no se puede programar.
    #[error("falta la plantilla del recordatorio {0:?}")]
    SinPlantilla(MomentoRecordatorio),
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

impl From<ErrorGuardar> for ErrorDeEventos {
    /// Traduce lo que dice el puerto de escritura.
    fn from(e: ErrorGuardar) -> Self {
        match e {
            ErrorGuardar::NoExiste => Self::NoExiste,
            ErrorGuardar::SinCupo => Self::SinCupo,
            ErrorGuardar::YaInscrito => Self::YaInscrito,
            ErrorGuardar::YaEnEspera => Self::YaEnEspera,
            ErrorGuardar::Conflicto => Self::Conflicto,
            ErrorGuardar::Almacen(a) => Self::Almacen(a),
        }
    }
}
