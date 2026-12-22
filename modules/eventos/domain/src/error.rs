//! El error del módulo de eventos: un dato que no cumple su regla o una operación que el estado no permite. Lo usan todos
//! los archivos del dominio; el adaptador de entrada lo traduce a HTTP sin exponer detalles internos.

/// Por qué una regla de eventos no se cumplió.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorEventos {
    /// Un dato que no se puede construir: qué campo y por qué.
    #[error("{campo}: {motivo}")]
    Dato { campo: &'static str, motivo: String },
    /// Un estado (de una inscripción o de un recordatorio) no pasa a ese otro.
    #[error("no puede pasar de {desde} a {a}")]
    Transicion { desde: &'static str, a: &'static str },
    /// Una inscripción cancelada no entra a la puerta.
    #[error("la inscripción está cancelada")]
    InscripcionCancelada,
    /// Quien ya llegó no se cancela: primero se deshace su llegada (aclarado 28 de la spec 020).
    #[error("la persona ya ingresó")]
    YaIngreso,
    /// Para entrar al grupo hay que haber pagado todo.
    #[error("la persona aún debe dinero")]
    ConDeuda,
    /// La persona de la lista de espera ya tiene una oferta de cupo vigente.
    #[error("la persona ya tiene una oferta de cupo vigente")]
    YaOfrecida,
    /// Una cuenta de cupos o de fechas se salió de rango.
    #[error("la cuenta se salió de rango")]
    Desborde,
}

impl ErrorEventos {
    /// Arma un [`ErrorEventos::Dato`]: los constructores validados de este módulo lo usan.
    pub(crate) fn dato(campo: &'static str, motivo: impl Into<String>) -> Self {
        Self::Dato {
            campo,
            motivo: motivo.into(),
        }
    }
}
