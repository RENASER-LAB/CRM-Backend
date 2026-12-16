//! Los datos de un evento de auditoría que el caso de uso pasa a los puertos de escritura, para que el adaptador deje la
//! fila en la MISMA transacción que cambia la publicación. Es un tipo mínimo de este módulo: cuando `kernel` traiga
//! `EventoAuditoria` (spec 013), lo reemplaza. El adaptador agrega lo que él sabe: la entidad, su id y lo que cambió.

use uuid::Uuid;

/// Quién actúa: una persona del equipo, la IA o el propio sistema (`auditoria.actor_tipo`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActorAuditoria {
    Equipo,
    Ia,
    Sistema,
}

impl ActorAuditoria {
    /// Texto tal como se guarda.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Equipo => "equipo",
            Self::Ia => "ia",
            Self::Sistema => "sistema",
        }
    }
}

/// Lo que el que llama sabe del evento. `herramienta` solo se llena cuando actúa la IA (la base lo exige).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatosAuditoria {
    pub actor: ActorAuditoria,
    pub usuario: Option<Uuid>,
    pub accion: String,
    pub herramienta: Option<String>,
    pub id_pedido: Option<String>,
}
