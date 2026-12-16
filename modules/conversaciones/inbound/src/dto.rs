//! Lo que entra y sale por HTTP, separado de los tipos del caso de uso (ARCH-03). Las fechas viajan en RFC 3339 y los textos
//! de las listas cerradas, con su código estable.

use conversaciones_api::MensajeParaEnviar;
use conversaciones_application::{
    Anotar, AsesorVista, CalificacionVista, ChatDetalleVista, ChatEstadoVista, ChatResumenVista,
    EntranteDelBot, EntranteRegistrado, FiltroBandeja, LineaVista, MensajeDelBot, MensajeVista, NotaVista,
    PasarChat, PaseVista, PedirPaseDelBot, PlantillaVista, ResolverChat, ResponderChat, RespuestaRapidaVista,
    VerChat,
};
use kernel::{CanalId, Pagina, PlantillaId, UsuarioId};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

// ----------------------------------------------------------------------------------------------------------------- entradas

/// Parámetros de `GET …/conversaciones`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FiltroDto {
    linea: Option<Uuid>,
    seccion: Option<String>,
    q: Option<String>,
    despues: Option<String>,
    limite: Option<u16>,
}

impl From<FiltroDto> for FiltroBandeja {
    fn from(f: FiltroDto) -> Self {
        Self {
            linea: f.linea.map(CanalId::desde),
            seccion: f.seccion,
            q: f.q,
            despues: f.despues,
            limite: f.limite,
        }
    }
}

/// Parámetros de `GET …/conversaciones/{c}`: la página de mensajes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PaginaMensajesDto {
    mensajes_limite: Option<u16>,
    antes: Option<String>,
}

impl From<PaginaMensajesDto> for VerChat {
    fn from(p: PaginaMensajesDto) -> Self {
        Self {
            mensajes_limite: p.mensajes_limite,
            antes: p.antes,
        }
    }
}

/// Parámetros de `GET …/plantillas`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LineaDto {
    pub linea: Option<Uuid>,
}

/// Cuerpo de `POST …/mensajes`: un texto o una plantilla.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResponderDto {
    contenido: Option<String>,
    plantilla_id: Option<Uuid>,
}

impl From<ResponderDto> for ResponderChat {
    fn from(d: ResponderDto) -> Self {
        Self {
            contenido: d.contenido,
            plantilla_id: d.plantilla_id.map(PlantillaId::desde),
        }
    }
}

/// Cuerpo de `POST …/pasar`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PasarDto {
    a: Uuid,
    nota: String,
}

impl From<PasarDto> for PasarChat {
    fn from(d: PasarDto) -> Self {
        Self {
            a: UsuarioId::desde(d.a),
            nota: d.nota,
        }
    }
}

/// Cuerpo de `POST …/resolver`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolverDto {
    motivo: String,
}

impl From<ResolverDto> for ResolverChat {
    fn from(d: ResolverDto) -> Self {
        Self { motivo: d.motivo }
    }
}

/// Cuerpo de `POST …/notas`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotaEntradaDto {
    texto: String,
}

impl From<NotaEntradaDto> for Anotar {
    fn from(d: NotaEntradaDto) -> Self {
        Self { texto: d.texto }
    }
}

/// Cuerpo de `POST /v1/bot/empresas/{e}/mensajes-entrantes`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntranteDto {
    telefono_contacto: String,
    tema: Option<String>,
    tipo: Option<String>,
    contenido: Option<String>,
    id_externo: String,
    #[serde(default, with = "time::serde::rfc3339::option")]
    enviado_en: Option<OffsetDateTime>,
}

impl From<EntranteDto> for EntranteDelBot {
    fn from(d: EntranteDto) -> Self {
        Self {
            telefono_contacto: d.telefono_contacto,
            tema: d.tema,
            tipo: d.tipo.unwrap_or_else(|| "texto".to_owned()),
            contenido: d.contenido,
            id_externo: d.id_externo,
            enviado_en: d.enviado_en,
        }
    }
}

/// Cuerpo de `POST …/conversaciones/{c}/mensajes-del-bot`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MensajeDelBotDto {
    tipo: Option<String>,
    contenido: Option<String>,
    id_externo: String,
    #[serde(default, with = "time::serde::rfc3339::option")]
    enviado_en: Option<OffsetDateTime>,
}

impl From<MensajeDelBotDto> for MensajeDelBot {
    fn from(d: MensajeDelBotDto) -> Self {
        Self {
            tipo: d.tipo.unwrap_or_else(|| "texto".to_owned()),
            contenido: d.contenido,
            id_externo: d.id_externo,
            enviado_en: d.enviado_en,
        }
    }
}

/// Cuerpo de `POST …/conversaciones/{c}/pase`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PedirPaseDto {
    motivo: String,
    resumen: Option<String>,
}

impl From<PedirPaseDto> for PedirPaseDelBot {
    fn from(d: PedirPaseDto) -> Self {
        Self {
            motivo: d.motivo,
            resumen: d.resumen,
        }
    }
}

/// Cuerpo de `POST …/conversaciones/{c}/calificacion`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CalificacionEntradaDto {
    pub temperatura: String,
    pub razon: String,
}

/// Parámetros de `POST …/cola-salida/arrendar`: cuántos mensajes quiere el bot.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoteDto {
    pub limite: Option<u16>,
}

/// Cuerpo de `POST …/cola-salida/{mensaje}/confirmacion`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfirmacionDto {
    pub estado: String,
    pub id_externo: Option<String>,
}

// ------------------------------------------------------------------------------------------------------------------ salidas

/// Un número de WhatsApp y cuántos chats esperan en él.
#[derive(Serialize)]
pub struct LineaSalidaDto {
    id: Uuid,
    nombre: String,
    telefono: String,
    responsable_id: Option<Uuid>,
    usos: Vec<String>,
    esperando: i64,
}

impl From<LineaVista> for LineaSalidaDto {
    fn from(l: LineaVista) -> Self {
        Self {
            id: l.id.valor(),
            nombre: l.nombre,
            telefono: l.telefono,
            responsable_id: l.responsable.map(UsuarioId::valor),
            usos: l.usos,
            esperando: l.esperando,
        }
    }
}

/// Una fila de la bandeja.
#[derive(Serialize)]
pub struct ChatResumenDto {
    id: Uuid,
    contacto_id: Uuid,
    contacto_nombre: Option<String>,
    contacto_telefono: Option<String>,
    linea_id: Uuid,
    tema: &'static str,
    estado: &'static str,
    asesor_id: Option<Uuid>,
    motivo_cierre: Option<&'static str>,
    #[serde(with = "time::serde::rfc3339")]
    ultimo_mensaje_en: OffsetDateTime,
    no_leidos: i64,
}

impl From<ChatResumenVista> for ChatResumenDto {
    fn from(c: ChatResumenVista) -> Self {
        Self {
            id: c.id.valor(),
            contacto_id: c.contacto_id.valor(),
            contacto_nombre: c.contacto_nombre,
            contacto_telefono: c.contacto_telefono,
            linea_id: c.linea_id.valor(),
            tema: c.tema.codigo(),
            estado: c.estado.codigo(),
            asesor_id: c.asesor.map(UsuarioId::valor),
            motivo_cierre: c.motivo_cierre.map(|m| m.codigo()),
            ultimo_mensaje_en: c.ultimo_mensaje_en,
            no_leidos: c.no_leidos,
        }
    }
}

/// Una página de la bandeja: los chats y el cursor de la siguiente (`null` si no hay más).
#[derive(Serialize)]
pub struct PaginaBandejaDto {
    datos: Vec<ChatResumenDto>,
    siguiente: Option<String>,
}

impl<C: std::fmt::Display> From<Pagina<ChatResumenVista, C>> for PaginaBandejaDto {
    fn from(p: Pagina<ChatResumenVista, C>) -> Self {
        Self {
            datos: p.datos.into_iter().map(Into::into).collect(),
            siguiente: p.siguiente.map(|c| c.to_string()),
        }
    }
}

/// Un mensaje de un chat.
#[derive(Serialize)]
pub struct MensajeDto {
    id: Uuid,
    autor: &'static str,
    autor_id: Option<Uuid>,
    desde: Option<String>,
    tipo: &'static str,
    contenido: Option<String>,
    plantilla_id: Option<Uuid>,
    estado_entrega: Option<&'static str>,
    #[serde(with = "time::serde::rfc3339")]
    enviado_en: OffsetDateTime,
}

impl From<MensajeVista> for MensajeDto {
    fn from(m: MensajeVista) -> Self {
        Self {
            id: m.id.valor(),
            autor: m.autor.codigo(),
            autor_id: m.autor_id.map(UsuarioId::valor),
            desde: m.desde,
            tipo: m.tipo.codigo(),
            contenido: m.contenido,
            plantilla_id: m.plantilla_id.map(PlantillaId::valor),
            estado_entrega: m.estado_entrega.map(|e| e.codigo()),
            enviado_en: m.enviado_en,
        }
    }
}

/// Un pase: quién se lo pasó a quién y por qué.
#[derive(Serialize)]
pub struct PaseDto {
    de: Option<Uuid>,
    a: Option<Uuid>,
    destino: &'static str,
    motivo: String,
    resumen: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    creado_en: OffsetDateTime,
}

impl From<PaseVista> for PaseDto {
    fn from(p: PaseVista) -> Self {
        Self {
            de: p.de.map(UsuarioId::valor),
            a: p.a.map(UsuarioId::valor),
            destino: p.destino.codigo(),
            motivo: p.motivo,
            resumen: p.resumen,
            creado_en: p.creado_en,
        }
    }
}

/// La calificación vigente de la IA.
#[derive(Serialize)]
pub struct CalificacionDto {
    temperatura: &'static str,
    razon: String,
    #[serde(with = "time::serde::rfc3339")]
    creado_en: OffsetDateTime,
}

impl From<CalificacionVista> for CalificacionDto {
    fn from(c: CalificacionVista) -> Self {
        Self {
            temperatura: c.temperatura.codigo(),
            razon: c.razon,
            creado_en: c.creado_en,
        }
    }
}

/// Un apunte del equipo sobre la persona.
#[derive(Serialize)]
pub struct NotaDto {
    id: Uuid,
    autor_id: Uuid,
    texto: String,
    #[serde(with = "time::serde::rfc3339")]
    creado_en: OffsetDateTime,
}

impl From<NotaVista> for NotaDto {
    fn from(n: NotaVista) -> Self {
        Self {
            id: n.id,
            autor_id: n.autor.valor(),
            texto: n.texto,
            creado_en: n.creado_en,
        }
    }
}

/// Un chat completo con su página de mensajes.
#[derive(Serialize)]
pub struct ChatDetalleDto {
    #[serde(flatten)]
    resumen: ChatResumenDto,
    version: i32,
    #[serde(with = "time::serde::rfc3339")]
    iniciada_en: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    cerrada_en: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    ultimo_mensaje_contacto_en: Option<OffsetDateTime>,
    responsable_de_la_linea: Option<Uuid>,
    mensajes: Vec<MensajeDto>,
    anteriores: Option<String>,
    pase: Option<PaseDto>,
    pase_entre_asesores: Option<PaseDto>,
    calificacion: Option<CalificacionDto>,
    notas: Vec<NotaDto>,
}

impl From<ChatDetalleVista> for ChatDetalleDto {
    fn from(c: ChatDetalleVista) -> Self {
        Self {
            resumen: c.resumen.into(),
            version: c.version.0,
            iniciada_en: c.iniciada_en,
            cerrada_en: c.cerrada_en,
            ultimo_mensaje_contacto_en: c.ultimo_mensaje_contacto_en,
            responsable_de_la_linea: c.responsable_de_la_linea.map(UsuarioId::valor),
            mensajes: c.mensajes.into_iter().map(Into::into).collect(),
            anteriores: c.anteriores.map(|a| a.to_string()),
            pase: c.pase.map(Into::into),
            pase_entre_asesores: c.pase_entre_asesores.map(Into::into),
            calificacion: c.calificacion.map(Into::into),
            notas: c.notas.into_iter().map(Into::into).collect(),
        }
    }
}

/// Cómo quedó un chat tras un comando.
#[derive(Serialize)]
pub struct ChatEstadoDto {
    id: Uuid,
    estado: &'static str,
    asesor_id: Option<Uuid>,
    motivo_cierre: Option<&'static str>,
    version: i32,
}

impl From<ChatEstadoVista> for ChatEstadoDto {
    fn from(c: ChatEstadoVista) -> Self {
        Self {
            id: c.id.valor(),
            estado: c.estado.codigo(),
            asesor_id: c.asesor.map(UsuarioId::valor),
            motivo_cierre: c.motivo_cierre.map(|m| m.codigo()),
            version: c.version.0,
        }
    }
}

/// Una plantilla de WhatsApp.
#[derive(Serialize)]
pub struct PlantillaDto {
    id: Uuid,
    linea_id: Uuid,
    nombre: String,
    idioma: String,
    categoria: String,
    cuerpo: String,
    estado_meta: String,
}

impl From<PlantillaVista> for PlantillaDto {
    fn from(p: PlantillaVista) -> Self {
        Self {
            id: p.id.valor(),
            linea_id: p.linea_id.valor(),
            nombre: p.nombre,
            idioma: p.idioma,
            categoria: p.categoria,
            cuerpo: p.cuerpo,
            estado_meta: p.estado_meta,
        }
    }
}

/// Una persona a la que se le puede pasar un chat.
#[derive(Serialize)]
pub struct AsesorDto {
    id: Uuid,
    nombre: String,
}

impl From<AsesorVista> for AsesorDto {
    fn from(a: AsesorVista) -> Self {
        Self {
            id: a.id.valor(),
            nombre: a.nombre,
        }
    }
}

/// Un texto listo para responder.
#[derive(Serialize)]
pub struct RespuestaRapidaDto {
    id: Uuid,
    titulo: String,
    texto: String,
}

impl From<RespuestaRapidaVista> for RespuestaRapidaDto {
    fn from(r: RespuestaRapidaVista) -> Self {
        Self {
            id: r.id,
            titulo: r.titulo,
            texto: r.texto,
        }
    }
}

/// Lo que se le responde al bot al registrar un mensaje entrante.
#[derive(Serialize)]
pub struct EntranteRegistradoDto {
    conversacion_id: Uuid,
    mensaje_id: Uuid,
    duplicado: bool,
    chat_nuevo: bool,
}

impl From<EntranteRegistrado> for EntranteRegistradoDto {
    fn from(e: EntranteRegistrado) -> Self {
        Self {
            conversacion_id: e.conversacion.valor(),
            mensaje_id: e.mensaje.valor(),
            duplicado: e.duplicado,
            chat_nuevo: e.chat_nuevo,
        }
    }
}

/// Lo que se le responde al bot al registrar un mensaje suyo.
#[derive(Serialize)]
pub struct MensajeDelBotRegistradoDto {
    pub mensaje_id: Uuid,
    pub duplicado: bool,
}

/// Un mensaje del equipo por enviar, tal como lo lee el bot de la cola de salida.
#[derive(Serialize)]
pub struct SalidaDto {
    mensaje_id: Uuid,
    conversacion_id: Uuid,
    desde_linea: String,
    para_telefono: Option<String>,
    tipo: &'static str,
    contenido: String,
    plantilla: Option<PlantillaDeSalidaDto>,
}

/// El nombre y el idioma de la plantilla que hay que enviar.
#[derive(Serialize)]
struct PlantillaDeSalidaDto {
    nombre: String,
    idioma: String,
}

impl From<MensajeParaEnviar> for SalidaDto {
    fn from(m: MensajeParaEnviar) -> Self {
        Self {
            mensaje_id: m.id.valor(),
            conversacion_id: m.conversacion.valor(),
            desde_linea: m.desde_linea,
            para_telefono: m.para_telefono,
            tipo: m.tipo,
            contenido: m.contenido,
            plantilla: m
                .plantilla
                .map(|(nombre, idioma)| PlantillaDeSalidaDto { nombre, idioma }),
        }
    }
}

/// El estado en que quedó un mensaje tras confirmarlo.
#[derive(Serialize)]
pub struct EntregaDto {
    pub estado: &'static str,
}
