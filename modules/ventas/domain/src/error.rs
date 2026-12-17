//! El error del módulo de ventas: lo que puede fallar al armar montos, pedidos, pagos y reembolsos.

/// Por qué una regla de ventas no se cumple. Lo traducen los adaptadores de entrada a un error HTTP; el dominio no sabe de eso.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorVentas {
    /// Un dato que no cumple su regla: qué campo y por qué.
    #[error("{campo}: {motivo}")]
    Dato {
        campo: &'static str,
        motivo: &'static str,
    },
    /// Se mezclaron dos monedas en una suma, una resta o una comparación.
    #[error("no se pueden mezclar monedas ({izquierda} y {derecha})")]
    MonedaDistinta {
        izquierda: &'static str,
        derecha: &'static str,
    },
    /// El monto sería negativo, desbordaría o no cabría en `numeric(12,2)`.
    #[error("el monto debe estar entre 0 y 9999999999.99")]
    MontoFueraDeRango,
    /// El cambio de estado no está permitido (por ejemplo, aprobar un pago ya rechazado).
    #[error("no se puede pasar de {de} a {a}")]
    TransicionInvalida { de: &'static str, a: &'static str },
    /// Solo se reembolsa un pago aprobado.
    #[error("solo se reembolsa un pago aprobado")]
    PagoNoAprobado,
    /// Los reembolsos sumarían más que el pago.
    #[error("los reembolsos no pueden pasar del monto del pago")]
    ReembolsoExcedido,
    /// Quien registró el reembolso no puede aprobarlo ni rechazarlo, tampoco si es Administrador (aclarados 9 y 24 de la spec 020).
    #[error("quien registró el reembolso no puede aprobarlo ni rechazarlo")]
    AprobadorEsSolicitante,
    /// El reembolso ya tiene quien lo aprobó.
    #[error("el reembolso ya fue aprobado")]
    ReembolsoYaAprobado,
    /// El reembolso ya se rechazó.
    #[error("el reembolso ya fue rechazado")]
    ReembolsoYaRechazado,
}

impl ErrorVentas {
    /// Un dato inválido de `campo`, con su motivo. La usan los constructores de este módulo y los casos de uso.
    pub const fn dato(campo: &'static str, motivo: &'static str) -> Self {
        Self::Dato { campo, motivo }
    }
}
