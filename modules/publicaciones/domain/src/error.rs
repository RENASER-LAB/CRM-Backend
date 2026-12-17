//! Errores del dominio de publicaciones. Cada uno dice qué regla se rompió, sin detalles de HTTP ni de la base
//! (el adaptador de entrada arma la respuesta; ARCH-01 y ARCH-08).

/// Lo que puede salir mal al construir o mover una publicación. Lo devuelven [`crate::Formato`], [`crate::Estado`],
/// [`crate::Laminas`], [`crate::ReglaRed`] y [`crate::Publicacion`]; los casos de uso lo traducen a su propio error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorPublicacion {
    /// Un dato que no cumple su regla: qué campo y por qué, en palabras para la persona.
    #[error("{campo}: {motivo}")]
    Dato { campo: &'static str, motivo: String },
    /// El agente intentó un cambio de estado que no le toca (aprobar o descartar es de Coordinación).
    #[error("el agente no puede pasar una publicación de «{desde}» a «{hacia}»")]
    TransicionNoPermitida {
        desde: &'static str,
        hacia: &'static str,
    },
    /// Los órdenes de las láminas no son 1..N sin huecos ni repetidos.
    #[error("las láminas deben numerarse de 1 a {total} sin huecos ni repetidos")]
    OrdenDeLaminas { total: usize },
    /// La cantidad de láminas no entra en la regla del formato.
    #[error("el formato pide de {minimo} a {maximo} láminas y llegaron {llegaron}")]
    CantidadDeLaminas {
        minimo: usize,
        maximo: usize,
        llegaron: usize,
    },
    /// Una lámina sigue sin archivo: no se puede mandar a aprobar una publicación incompleta.
    #[error("la lámina {orden} todavía no tiene su imagen")]
    LaminaSinArchivo { orden: u16 },
    /// Coordinación (o el sistema) pidió un cambio de estado de la publicación que su estado actual no admite (spec 023).
    #[error("una publicación en «{desde}» no puede pasar a «{hacia}»")]
    CambioDeEstado {
        desde: &'static str,
        hacia: &'static str,
    },
    /// Un destino no puede hacer ese movimiento desde su estado (máquina de estados del destino, 023-R14).
    #[error("un destino en «{desde}» no puede pasar a «{hacia}»")]
    TransicionDeDestino {
        desde: &'static str,
        hacia: &'static str,
    },
}

impl ErrorPublicacion {
    /// Atajo para los errores de un dato suelto; lo usan los constructores validados del crate.
    pub(crate) fn dato(campo: &'static str, motivo: &str) -> Self {
        Self::Dato {
            campo,
            motivo: motivo.to_owned(),
        }
    }
}
