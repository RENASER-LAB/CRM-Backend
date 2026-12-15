//! Las filas que comparten los dos lados: la del chat cargado para cambiarlo. Una fila que no cumple las reglas del dominio es
//! un dato roto de la base: error interno, no un dato válido.

use conversaciones_application::ports::outbound::ChatCargado;
use conversaciones_domain::{
    Conversacion, DatosConversacion, ErrorDato, EstadoConversacion, MotivoCierre, Tema,
};
use kernel::{CanalId, ContactoId, ConversacionId, ErrorAlmacen, UsuarioId, Version};
use sqlx::FromRow;
use time::OffsetDateTime;
use uuid::Uuid;

/// Error de una fila que no cumple las reglas del dominio: interno.
pub(crate) fn corrupto(e: ErrorDato) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("fila de chat inválida: {e}"))
}

/// El chat con el responsable de su número, tal como lo devuelve [`SQL_CARGAR`].
#[derive(FromRow)]
pub(crate) struct FilaCarga {
    id: Uuid,
    contacto_id: Uuid,
    canal_id: Uuid,
    tema: String,
    estado: String,
    asesor_id: Option<Uuid>,
    motivo_cierre: Option<String>,
    ultimo_mensaje_contacto_en: Option<OffsetDateTime>,
    version: i32,
    responsable_id: Option<Uuid>,
}

/// Lee un chat y el responsable de su número (si el número tiene): lo que necesitan las transiciones del dominio.
pub(crate) const SQL_CARGAR: &str =
    "SELECT c.id, c.contacto_id, c.canal_id, c.tema, c.estado, c.asesor_id, c.motivo_cierre,
        c.ultimo_mensaje_contacto_en, c.version, l.responsable_id
    FROM conversaciones.conversaciones c
    LEFT JOIN conversaciones.lineas_whatsapp l ON l.empresa_id = c.empresa_id AND l.canal_id = c.canal_id
    WHERE c.empresa_id = $1 AND c.id = $2";

impl FilaCarga {
    /// Vuelve a validar lo que viene de la base y reconstruye el chat con [`Conversacion::reconstruir`].
    pub(crate) fn a_cargado(self) -> Result<ChatCargado, ErrorAlmacen> {
        let conversacion = Conversacion::reconstruir(DatosConversacion {
            id: ConversacionId::desde(self.id),
            contacto: ContactoId::desde(self.contacto_id),
            canal: CanalId::desde(self.canal_id),
            tema: Tema::desde_texto(&self.tema).map_err(corrupto)?,
            estado: EstadoConversacion::desde_texto(&self.estado).map_err(corrupto)?,
            asesor: self.asesor_id.map(UsuarioId::desde),
            motivo_cierre: self
                .motivo_cierre
                .as_deref()
                .map(MotivoCierre::desde_texto)
                .transpose()
                .map_err(corrupto)?,
            ultimo_mensaje_contacto_en: self.ultimo_mensaje_contacto_en,
            version: Version(self.version),
        })
        .map_err(corrupto)?;
        Ok(ChatCargado {
            conversacion,
            responsable: self.responsable_id.map(UsuarioId::desde),
        })
    }
}
