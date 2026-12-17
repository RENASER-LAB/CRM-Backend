//! Las filas que comparten los dos lados: la del chat cargado para cambiarlo. Una fila que no cumple las reglas del dominio es
//! un dato roto de la base: error interno, no un dato válido.

use conversaciones_api::{EstadoCanal, Plataforma};
use conversaciones_application::ports::outbound::ChatCargado;
use conversaciones_application::{CanalVista, LineaVista};
use conversaciones_domain::{
    Conversacion, DatosConversacion, ErrorDato, EstadoConversacion, MotivoCierre, Tema,
};
use kernel::{CanalId, ContactoId, ConversacionId, ErrorAlmacen, MarcaId, UsuarioId, Version};
use sqlx::FromRow;
use time::OffsetDateTime;
use uuid::Uuid;

/// Una plantilla como la devuelve `SELECT`/`RETURNING`: id, número, nombre, idioma, categoría, cuerpo, estado en Meta y versión.
pub(crate) type FilaPlantilla = (Uuid, Uuid, String, String, String, String, String, i32);

/// Un mensaje cargado para reenviarlo: id, chat, autor, tipo, contenido, plantilla, estado de entrega y hora de envío.
pub(crate) type FilaMensaje = (
    Uuid,
    Uuid,
    Option<Uuid>,
    String,
    Option<String>,
    Option<Uuid>,
    Option<String>,
    OffsetDateTime,
);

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
    marca_id: Option<Uuid>,
}

/// Lee un chat, el responsable de su número (si el número tiene) y la marca de su canal (spec 026 y 028): lo que necesitan las transiciones del
/// dominio y el filtro por marca de los comandos (spec 028), sin otro viaje.
pub(crate) const SQL_CARGAR: &str =
    "SELECT c.id, c.contacto_id, c.canal_id, c.tema, c.estado, c.asesor_id, c.motivo_cierre,
        c.ultimo_mensaje_contacto_en, c.version, l.responsable_id, ca.marca_id
    FROM conversaciones.conversaciones c
    LEFT JOIN conversaciones.lineas_whatsapp l ON l.empresa_id = c.empresa_id AND l.canal_id = c.canal_id
    LEFT JOIN conversaciones.canales ca ON ca.empresa_id = c.empresa_id AND ca.id = c.canal_id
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
            marca: self.marca_id.map(MarcaId::desde),
        })
    }
}

/// Un número tal como lo devuelve `linea_sql!`: lo comparten la lectura (la lista) y la escritura (cómo quedó).
#[derive(FromRow)]
pub(crate) struct FilaLinea {
    canal_id: Uuid,
    nombre: String,
    telefono_e164: String,
    responsable_id: Option<Uuid>,
    marca_id: Option<Uuid>,
    client_id: Option<String>,
    version: i32,
    usos: Vec<String>,
    esperando: i64,
}

impl From<FilaLinea> for LineaVista {
    /// Copia los textos de la base a la vista.
    fn from(f: FilaLinea) -> Self {
        Self {
            id: CanalId::desde(f.canal_id),
            nombre: f.nombre,
            telefono: f.telefono_e164,
            responsable: f.responsable_id.map(UsuarioId::desde),
            marca_id: f.marca_id,
            client_id: f.client_id,
            version: Version(f.version),
            usos: f.usos,
            esperando: f.esperando,
        }
    }
}

/// Un canal tal como lo devuelve `SELECT` o `RETURNING` con [`columnas_canal`].
#[derive(FromRow)]
pub(crate) struct FilaCanal {
    id: Uuid,
    marca_id: Option<Uuid>,
    plataforma: String,
    nombre: String,
    id_externo: String,
    estado: String,
    requiere_autorizacion: bool,
    integracion_id: Option<Uuid>,
    cuenta_anuncios_id: Option<Uuid>,
    version: i32,
}

impl FilaCanal {
    /// Pasa la fila a la vista. Una plataforma o un estado fuera de lista es un dato roto de la base (la tabla los acota con
    /// `CHECK`): error interno.
    pub(crate) fn a_vista(self) -> Result<CanalVista, ErrorAlmacen> {
        let roto =
            |campo: &str, valor: &str| ErrorAlmacen::Interno(format!("canal con {campo} inválido: {valor}"));
        Ok(CanalVista {
            id: CanalId::desde(self.id),
            marca_id: self.marca_id.map(MarcaId::desde),
            plataforma: Plataforma::desde_codigo(&self.plataforma)
                .ok_or_else(|| roto("plataforma", &self.plataforma))?,
            nombre: self.nombre,
            id_externo: self.id_externo,
            estado: EstadoCanal::desde_codigo(&self.estado).ok_or_else(|| roto("estado", &self.estado))?,
            requiere_autorizacion: self.requiere_autorizacion,
            integracion_id: self.integracion_id,
            cuenta_anuncios_id: self.cuenta_anuncios_id,
            version: Version(self.version),
        })
    }
}
