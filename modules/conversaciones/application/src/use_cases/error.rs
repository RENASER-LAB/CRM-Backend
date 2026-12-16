//! El error que comparten todos los casos de uso de chats, con su traducción desde los errores del dominio y de los puertos.

use crate::ports::outbound::{ErrorContacto, ErrorGuardar};
use conversaciones_api::ErrorSalida;
use conversaciones_domain::{CursorInvalido, ErrorChat, ErrorDato};
use kernel::ErrorAlmacen;

/// Por qué falló un caso de uso de chats.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorChats {
    #[error(transparent)]
    DatoInvalido(#[from] ErrorDato),
    /// El chat no admite lo que se le pide (no es suyo, ventana cerrada, ya está tomado…).
    #[error(transparent)]
    Chat(#[from] ErrorChat),
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    #[error("la empresa está suspendida")]
    EmpresaSuspendida,
    /// El chat o el mensaje no existe en la empresa.
    #[error("no existe en la empresa")]
    NoExiste,
    #[error("el actor no tiene permiso")]
    SinPermiso,
    #[error("el chat cambió desde que se leyó")]
    ConflictoVersion,
    #[error("el cursor no es válido")]
    CursorInvalido,
    #[error("la empresa no tiene esa línea")]
    LineaNoExiste,
    #[error("el id externo ya es de otro mensaje")]
    IdExternoRepetido,
    /// Ya hay otro con ese valor (el teléfono o el `client_id` de un número, el nombre de una plantilla en su número).
    #[error("ya existe otro con ese {0}")]
    YaExiste(&'static str),
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

impl From<CursorInvalido> for ErrorChats {
    /// Un cursor que no se puede leer es un pedido mal formado.
    fn from(_: CursorInvalido) -> Self {
        Self::CursorInvalido
    }
}

impl From<ErrorGuardar> for ErrorChats {
    /// Pasa el error del almacén a uno del caso de uso.
    fn from(e: ErrorGuardar) -> Self {
        match e {
            ErrorGuardar::ConflictoVersion => Self::ConflictoVersion,
            ErrorGuardar::NoExiste => Self::NoExiste,
            ErrorGuardar::LineaNoExiste => Self::LineaNoExiste,
            ErrorGuardar::IdExternoRepetido => Self::IdExternoRepetido,
            ErrorGuardar::YaExiste(campo) => Self::YaExiste(campo),
            ErrorGuardar::CanalDeWhatsapp => Self::DatoInvalido(ErrorDato::nuevo(
                "canal",
                "es un número de WhatsApp: su nombre y su marca se editan en las líneas",
            )),
            ErrorGuardar::MarcaNoExiste => {
                Self::DatoInvalido(ErrorDato::nuevo("marca_id", "esa marca no existe en la empresa"))
            }
            ErrorGuardar::Almacen(a) => Self::Almacen(a),
        }
    }
}

impl From<ErrorContacto> for ErrorChats {
    /// Pasa el error de buscar o crear el contacto: el teléfono malo es un dato inválido del pedido.
    fn from(e: ErrorContacto) -> Self {
        match e {
            ErrorContacto::TelefonoInvalido => Self::DatoInvalido(ErrorDato::nuevo(
                "telefono_contacto",
                "escribe el teléfono en formato internacional, por ejemplo +51987654321",
            )),
            ErrorContacto::EmpresaNoExiste => Self::EmpresaNoExiste,
            ErrorContacto::EmpresaSuspendida => Self::EmpresaSuspendida,
            ErrorContacto::Almacen(a) => Self::Almacen(a),
        }
    }
}

impl From<ErrorChats> for ErrorSalida {
    /// Pasa el error del caso de uso al de la API pública de la cola de salida (lo que otro módulo, como Meta, ve).
    fn from(e: ErrorChats) -> Self {
        match e {
            ErrorChats::EmpresaNoExiste => Self::EmpresaNoExiste,
            ErrorChats::EmpresaSuspendida => Self::EmpresaSuspendida,
            ErrorChats::NoExiste => Self::MensajeNoExiste,
            ErrorChats::IdExternoRepetido => Self::IdExternoRepetido,
            ErrorChats::DatoInvalido(d) => Self::DatoInvalido {
                campo: d.campo,
                motivo: d.motivo,
            },
            ErrorChats::Almacen(a) => Self::Almacen(a),
            otro => Self::Almacen(ErrorAlmacen::Interno(format!(
                "error inesperado en la cola de salida: {otro}"
            ))),
        }
    }
}
