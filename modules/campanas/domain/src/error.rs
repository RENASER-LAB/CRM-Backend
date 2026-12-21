//! Las reglas de campañas que se pueden romper. Un dato mal escrito lleva su campo (422); lo demás choca con el estado (409).

/// Por qué el dominio no acepta un cambio.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorCampanas {
    /// Un dato no cumple su regla: `campo` es el nombre que usa la API.
    #[error("{campo}: {motivo}")]
    Dato { campo: &'static str, motivo: String },
    /// Los datos de una campaña publicada o terminada ya no se editan (el cuestionario sí, con su regla).
    #[error("la campaña ya no está en borrador")]
    CampanaPublicada,
    /// Se pidió un paso que todavía no toca.
    #[error("ese paso todavía no toca: falta el paso {0}")]
    PasoFueraDeOrden(u8),
    /// Falta algo para publicar: cada motivo en palabras simples.
    #[error("falta para publicar: {}", .0.join("; "))]
    FaltaParaPublicar(Vec<String>),
    /// El cambio de estado no existe (por ejemplo, terminar una campaña en borrador).
    #[error("no se puede pasar de {desde} a {hacia}")]
    Transicion {
        desde: &'static str,
        hacia: &'static str,
    },
}

/// Atajo para un error de dato.
pub(crate) fn dato(campo: &'static str, motivo: impl Into<String>) -> ErrorCampanas {
    ErrorCampanas::Dato {
        campo,
        motivo: motivo.into(),
    }
}
