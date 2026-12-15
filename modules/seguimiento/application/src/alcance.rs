//! Qué parte del seguimiento ve una persona (decisión del dueño, 018-R6): lo propio, o todo si tiene `seguimiento:ver_todo`.

use kernel::UsuarioId;

/// El alcance de quien pregunta. Los casos de uso lo deciden con `Actor::puede(…, SeguimientoVerTodo, …)` y lo pasan a cada
/// puerto, que lo aplica dentro del SQL (`asesor_id = persona`): lo ajeno no existe para esa persona (404) y no hace falta una
/// lectura de más antes de escribir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alcance {
    /// Toda la empresa: quien tiene `seguimiento:ver_todo`, y admin-plataforma.
    Todo,
    /// Solo las oportunidades cuyo asesor es esta persona.
    Propio(UsuarioId),
}

impl Alcance {
    /// La persona a la que se limita, o `None` si ve todo. Es lo que el adaptador compara con `asesor_id`.
    pub const fn persona(self) -> Option<UsuarioId> {
        match self {
            Self::Todo => None,
            Self::Propio(p) => Some(p),
        }
    }
}
