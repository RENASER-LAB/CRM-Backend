//! Lo que devuelven los casos de uso: vistas de texto plano, sin entidades del dominio. Las consultas las arman con SQL
//! directo (CQRS ligero) y los comandos las arman desde lo que acaban de guardar.

use conversaciones_api::{CanalPublico, EstadoCanal, Plataforma};
use conversaciones_domain::{
    AutorMensaje, CursorMensajes, DestinoPase, EstadoConversacion, EstadoEntrega, MotivoCierre, Tema,
    Temperatura, TipoMensaje,
};
use kernel::{CanalId, ContactoId, ConversacionId, MarcaId, MensajeId, PlantillaId, UsuarioId, Version};
use time::OffsetDateTime;
use uuid::Uuid;

/// Un número de WhatsApp de la empresa, con quién lo responde y cuántos chats esperan en él.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineaVista {
    pub id: CanalId,
    pub nombre: String,
    pub telefono: String,
    pub responsable: Option<UsuarioId>,
    /// La marca de la empresa a la que pertenece el número; de ella sale la marca de sus chats.
    pub marca_id: Option<Uuid>,
    /// El `client_id` de Keycloak de la cuenta de servicio del bot de este número.
    pub client_id: Option<String>,
    pub version: Version,
    pub usos: Vec<String>,
    /// Cuántos chats están en `esperando` en este número.
    pub esperando: i64,
}

/// Un canal de la empresa (spec 026), de cualquier plataforma, tal como lo ve el Administrador.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanalVista {
    pub id: CanalId,
    pub marca_id: Option<MarcaId>,
    pub plataforma: Plataforma,
    pub nombre: String,
    pub id_externo: String,
    pub estado: EstadoCanal,
    pub requiere_autorizacion: bool,
    /// Con qué autorización de Meta o TikTok se publica; lo enlaza la pieza de Meta, no estas rutas.
    pub integracion_id: Option<Uuid>,
    pub cuenta_anuncios_id: Option<Uuid>,
    pub version: Version,
}

impl CanalVista {
    /// Lo que ven los otros módulos de este canal: sin la versión ni la cuenta de anuncios.
    pub fn a_publico(self) -> CanalPublico {
        CanalPublico {
            id: self.id,
            marca_id: self.marca_id,
            plataforma: self.plataforma,
            nombre: self.nombre,
            id_externo: self.id_externo,
            estado: self.estado,
            requiere_autorizacion: self.requiere_autorizacion,
            integracion_id: self.integracion_id,
        }
    }
}

/// Una fila de la bandeja.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatResumenVista {
    pub id: ConversacionId,
    pub contacto_id: ContactoId,
    pub contacto_nombre: Option<String>,
    pub contacto_telefono: Option<String>,
    pub linea_id: CanalId,
    pub tema: Tema,
    pub estado: EstadoConversacion,
    pub asesor: Option<UsuarioId>,
    pub motivo_cierre: Option<MotivoCierre>,
    pub ultimo_mensaje_en: OffsetDateTime,
    /// Mensajes del contacto que el equipo todavía no leyó (después de `leida_hasta`).
    pub no_leidos: i64,
}

/// Un mensaje de un chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MensajeVista {
    pub id: MensajeId,
    pub autor: AutorMensaje,
    pub autor_id: Option<UsuarioId>,
    /// Desde dónde respondió el equipo: `app` (WhatsApp Business) o `crm`.
    pub desde: Option<String>,
    pub tipo: TipoMensaje,
    pub contenido: Option<String>,
    pub plantilla_id: Option<PlantillaId>,
    pub estado_entrega: Option<EstadoEntrega>,
    pub enviado_en: OffsetDateTime,
}

/// Un pase: quién se lo pasó a quién y por qué.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaseVista {
    pub de: Option<UsuarioId>,
    pub a: Option<UsuarioId>,
    pub destino: DestinoPase,
    pub motivo: String,
    pub resumen: Option<String>,
    pub creado_en: OffsetDateTime,
}

/// La calificación vigente de la IA: la última guardada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalificacionVista {
    pub temperatura: Temperatura,
    pub razon: String,
    pub creado_en: OffsetDateTime,
}

/// Un apunte del equipo sobre la persona.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotaVista {
    pub id: Uuid,
    pub autor: UsuarioId,
    pub texto: String,
    pub creado_en: OffsetDateTime,
}

/// Un chat completo: lo de la bandeja, sus mensajes por página, sus pases, su calificación y las notas de la persona.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatDetalleVista {
    pub resumen: ChatResumenVista,
    pub version: Version,
    pub iniciada_en: OffsetDateTime,
    pub cerrada_en: Option<OffsetDateTime>,
    pub ultimo_mensaje_contacto_en: Option<OffsetDateTime>,
    /// Quién responde el número del chat, para saber si la persona puede tomarlo.
    pub responsable_de_la_linea: Option<UsuarioId>,
    /// Los mensajes de esta página, en orden de lectura (el más antiguo primero).
    pub mensajes: Vec<MensajeVista>,
    /// Desde dónde pedir la página anterior; `None` si ya no hay más.
    pub anteriores: Option<CursorMensajes>,
    /// El último pase del bot a la cola, con su motivo y su resumen.
    pub pase: Option<PaseVista>,
    /// El último pase entre personas del equipo, con su nota.
    pub pase_entre_asesores: Option<PaseVista>,
    pub calificacion: Option<CalificacionVista>,
    pub notas: Vec<NotaVista>,
}

/// Cómo quedó un chat tras un comando.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatEstadoVista {
    pub id: ConversacionId,
    pub estado: EstadoConversacion,
    pub asesor: Option<UsuarioId>,
    pub motivo_cierre: Option<MotivoCierre>,
    pub version: Version,
}

/// Una plantilla de WhatsApp.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlantillaVista {
    pub id: PlantillaId,
    pub linea_id: CanalId,
    pub nombre: String,
    pub idioma: String,
    pub categoria: String,
    pub cuerpo: String,
    pub estado_meta: String,
    pub version: Version,
}

/// Una persona a la que se le puede pasar un chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsesorVista {
    pub id: UsuarioId,
    pub nombre: String,
}

/// Un texto listo para que el asesor responda.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RespuestaRapidaVista {
    pub id: Uuid,
    pub titulo: String,
    pub texto: String,
    pub version: Version,
}

/// Lo que se le dice al bot tras registrar un mensaje entrante.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntranteRegistrado {
    pub conversacion: ConversacionId,
    pub mensaje: MensajeId,
    /// El mensaje ya estaba registrado (mismo `id_externo`): no se hizo nada.
    pub duplicado: bool,
    /// Este mensaje abrió el chat.
    pub chat_nuevo: bool,
}
