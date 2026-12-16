//! Los errores del dominio de chats: un dato que no cumple su regla ([`ErrorDato`]) y una transición que el chat no admite
//! ([`ErrorChat`]). Los traduce a HTTP el adaptador de entrada; el dominio no sabe de HTTP (ARCH-01).

/// Un dato que no cumple su regla: qué campo y por qué.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{campo}: {motivo}")]
pub struct ErrorDato {
    pub campo: &'static str,
    pub motivo: String,
}

impl ErrorDato {
    /// Arma el error de un campo con su motivo; lo usan todos los valores de [`crate::valores`] y [`crate::estados`].
    pub fn nuevo(campo: &'static str, motivo: impl Into<String>) -> Self {
        Self {
            campo,
            motivo: motivo.into(),
        }
    }
}

/// Por qué un chat no admite lo que se le pide. Las reglas están en [`crate::Conversacion`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ErrorChat {
    /// Quien lo pide no tiene el chat (no es su asesor, o el chat no está con el equipo).
    #[error("el chat no es de quien lo pide")]
    NoEsSuyo,
    /// Otra persona ya lo tomó.
    #[error("el chat ya lo tiene otra persona")]
    YaTomado,
    /// El número tiene responsable y no es quien lo pide.
    #[error("el número tiene otro responsable")]
    NoEsElResponsable,
    /// El chat está resuelto.
    #[error("el chat está resuelto")]
    Cerrada,
    /// Pasaron más de 24 h desde el último mensaje del contacto: solo se puede mandar una plantilla.
    #[error("la ventana de 24 horas está cerrada: solo se puede mandar una plantilla")]
    VentanaCerrada,
    /// El estado del chat no admite esa operación.
    #[error("el chat no está en un estado que admita eso")]
    EstadoInvalido,
    /// No se puede pasar un chat a uno mismo.
    #[error("no puedes pasarte el chat a ti mismo")]
    ASiMismo,
    /// Solo se reenvía un mensaje que quedó `fallido`.
    #[error("el mensaje no está fallido")]
    NoEstaFallido,
    /// La plantilla no está aprobada o no es del número del chat.
    #[error("la plantilla no está disponible para este chat")]
    PlantillaNoDisponible,
}
