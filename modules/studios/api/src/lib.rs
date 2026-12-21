//! Lo único de Studios que otros módulos pueden usar. Todavía no hay consumidores: solo el id de una producción.

use uuid::Uuid;

/// Id de una producción de video, para que otro módulo la guarde como referencia.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProduccionId(pub Uuid);
