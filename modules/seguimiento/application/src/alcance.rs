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
    /// Lo suyo y también lo que no tiene asesor: lo que puede tomar para sí quien tiene `seguimiento:manejar` (decisión del
    /// dueño, 2026-12-16). Solo lo piden los comandos que se la asignan a sí misma.
    PropioOLibre(UsuarioId),
}

impl Alcance {
    /// La persona a la que se limita, o `None` si ve todo. Es lo que el adaptador compara con `asesor_id`.
    pub const fn persona(self) -> Option<UsuarioId> {
        match self {
            Self::Todo => None,
            Self::Propio(p) | Self::PropioOLibre(p) => Some(p),
        }
    }

    /// ¿Incluye también las oportunidades sin asesor?
    pub const fn incluye_libres(self) -> bool {
        matches!(self, Self::PropioOLibre(_))
    }
}
