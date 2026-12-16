//! Lo que entra y sale por HTTP, separado de los tipos del caso de uso (ARCH-03). Las fechas viajan en RFC 3339 y los textos
//! de las listas cerradas, con su código estable.

use conversaciones_api::MensajeParaEnviar;
use conversaciones_application::{
    Anotar, AsesorVista, CalificacionVista, CambiarCanal, CambiarLinea, CambiarPlantilla, CambiarRespuesta,
    CanalVista, ChatDetalleVista, ChatEstadoVista, ChatResumenVista, DatosCanal, DatosLinea, DatosPlantilla,
    DatosRespuesta, EntranteDelBot, EntranteRegistrado, FiltroBandeja, FiltroDeCanales, LineaVista,
    MensajeDelBot, MensajeVista, NotaVista, PasarChat, PaseVista, PedirPaseDelBot, PlantillaVista,
    ResolverChat, ResponderChat, RespuestaRapidaVista, VerChat,
};
use kernel::{CanalId, MarcaId, Pagina, PlantillaId, UsuarioId, Version};
use serde::{Deserialize, Deserializer, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

// ----------------------------------------------------------------------------------------------------------------- entradas

/// Parámetros de `GET …/canales`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FiltroCanalesDto {
    plataforma: Option<String>,
    marca_id: Option<Uuid>,
}

impl From<FiltroCanalesDto> for FiltroDeCanales {
    fn from(f: FiltroCanalesDto) -> Self {
        Self {
            plataforma: f.plataforma,
            marca_id: f.marca_id.map(MarcaId::desde),
        }
    }
}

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
    marca_id: Option<Uuid>,
    client_id: Option<String>,
    version: i32,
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
            marca_id: l.marca_id,
            client_id: l.client_id,
            version: l.version.0,
            usos: l.usos,
            esperando: l.esperando,
        }
    }
}

/// Un canal de una red social o de WhatsApp.
#[derive(Serialize)]
pub struct CanalDto {
    id: Uuid,
    marca_id: Option<Uuid>,
    plataforma: &'static str,
    nombre: String,
    id_externo: String,
    estado: &'static str,
    requiere_autorizacion: bool,
    integracion_id: Option<Uuid>,
    cuenta_anuncios_id: Option<Uuid>,
    version: i32,
}

impl From<CanalVista> for CanalDto {
    fn from(c: CanalVista) -> Self {
        Self {
            id: c.id.valor(),
            marca_id: c.marca_id.map(MarcaId::valor),
            plataforma: c.plataforma.codigo(),
            nombre: c.nombre,
            id_externo: c.id_externo,
            estado: c.estado.codigo(),
            requiere_autorizacion: c.requiere_autorizacion,
            integracion_id: c.integracion_id,
            cuenta_anuncios_id: c.cuenta_anuncios_id,
            version: c.version.0,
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
    version: i32,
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
            version: p.version.0,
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
    version: i32,
}

impl From<RespuestaRapidaVista> for RespuestaRapidaDto {
    fn from(r: RespuestaRapidaVista) -> Self {
        Self {
            id: r.id,
            titulo: r.titulo,
            texto: r.texto,
            version: r.version.0,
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

/// Un mensaje del equipo (o una plantilla del sistema) por enviar, tal como lo lee el bot de la cola de salida.
#[derive(Serialize)]
pub struct SalidaDto {
    mensaje_id: Uuid,
    conversacion_id: Uuid,
    desde_linea: String,
    para_telefono: Option<String>,
    tipo: &'static str,
    contenido: String,
    plantilla: Option<PlantillaDeSalidaDto>,
    variables: Vec<String>,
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
            variables: m.variables,
        }
    }
}

/// El estado en que quedó un mensaje tras confirmarlo.
#[derive(Serialize)]
pub struct EntregaDto {
    pub estado: &'static str,
}

// ------------------------------------------------------------------------------------------- administración

/// Distingue «vino `null`» (`Some(None)`) de «no vino» (`None`, por `#[serde(default)]`).
fn presente<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

/// Cuerpo de `POST …/lineas`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrearLineaDto {
    nombre: String,
    telefono: String,
    marca_id: Option<Uuid>,
    responsable_id: Option<Uuid>,
    client_id: Option<String>,
    #[serde(default)]
    usos: Vec<String>,
}

impl From<CrearLineaDto> for DatosLinea {
    fn from(d: CrearLineaDto) -> Self {
        Self {
            nombre: d.nombre,
            telefono: d.telefono,
            marca_id: d.marca_id,
            responsable_id: d.responsable_id.map(UsuarioId::desde),
            client_id: d.client_id,
            usos: d.usos,
        }
    }
}

/// Cuerpo de `PATCH …/lineas/{l}`: `"marca_id": null` quita la marca; no mandarlo la deja igual (igual con el responsable y
/// el `client_id`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditarLineaDto {
    version: i32,
    nombre: Option<String>,
    #[serde(default, deserialize_with = "presente")]
    marca_id: Option<Option<Uuid>>,
    #[serde(default, deserialize_with = "presente")]
    responsable_id: Option<Option<Uuid>>,
    #[serde(default, deserialize_with = "presente")]
    client_id: Option<Option<String>>,
    usos: Option<Vec<String>>,
}

impl From<EditarLineaDto> for CambiarLinea {
    fn from(d: EditarLineaDto) -> Self {
        Self {
            version: Version(d.version),
            nombre: d.nombre,
            marca_id: d.marca_id,
            responsable_id: d.responsable_id.map(|r| r.map(UsuarioId::desde)),
            client_id: d.client_id,
            usos: d.usos,
        }
    }
}

/// Cuerpo de `POST …/canales`. La integración y la cuenta de anuncios no se mandan: las enlaza la pieza de Meta.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrearCanalDto {
    plataforma: String,
    nombre: String,
    id_externo: String,
    marca_id: Option<Uuid>,
    #[serde(default)]
    requiere_autorizacion: bool,
}

impl From<CrearCanalDto> for DatosCanal {
    fn from(d: CrearCanalDto) -> Self {
        Self {
            plataforma: d.plataforma,
            nombre: d.nombre,
            id_externo: d.id_externo,
            marca_id: d.marca_id.map(MarcaId::desde),
            requiere_autorizacion: d.requiere_autorizacion,
        }
    }
}

/// Cuerpo de `PATCH …/canales/{c}`: `"marca_id": null` quita la marca; no mandarlo la deja igual.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditarCanalDto {
    version: i32,
    nombre: Option<String>,
    #[serde(default, deserialize_with = "presente")]
    marca_id: Option<Option<Uuid>>,
    estado: Option<String>,
    requiere_autorizacion: Option<bool>,
}

impl From<EditarCanalDto> for CambiarCanal {
    fn from(d: EditarCanalDto) -> Self {
        Self {
            version: Version(d.version),
            nombre: d.nombre,
            marca_id: d.marca_id.map(|m| m.map(MarcaId::desde)),
            estado: d.estado,
            requiere_autorizacion: d.requiere_autorizacion,
        }
    }
}

/// Cuerpo de `POST …/plantillas`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrearPlantillaDto {
    linea_id: Uuid,
    nombre: String,
    idioma: String,
    categoria: String,
    cuerpo: String,
    estado_meta: Option<String>,
}

impl From<CrearPlantillaDto> for DatosPlantilla {
    fn from(d: CrearPlantillaDto) -> Self {
        Self {
            linea_id: CanalId::desde(d.linea_id),
            nombre: d.nombre,
            idioma: d.idioma,
            categoria: d.categoria,
            cuerpo: d.cuerpo,
            estado_meta: d.estado_meta,
        }
    }
}

/// Cuerpo de `PATCH …/plantillas/{p}`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditarPlantillaDto {
    version: i32,
    nombre: Option<String>,
    idioma: Option<String>,
    categoria: Option<String>,
    cuerpo: Option<String>,
    estado_meta: Option<String>,
}

impl From<EditarPlantillaDto> for CambiarPlantilla {
    fn from(d: EditarPlantillaDto) -> Self {
        Self {
            version: Version(d.version),
            nombre: d.nombre,
            idioma: d.idioma,
            categoria: d.categoria,
            cuerpo: d.cuerpo,
            estado_meta: d.estado_meta,
        }
    }
}

/// Cuerpo de `POST …/respuestas-rapidas`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrearRespuestaDto {
    titulo: String,
    texto: String,
}

impl From<CrearRespuestaDto> for DatosRespuesta {
    fn from(d: CrearRespuestaDto) -> Self {
        Self {
            titulo: d.titulo,
            texto: d.texto,
        }
    }
}

/// Cuerpo de `PATCH …/respuestas-rapidas/{r}`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditarRespuestaDto {
    version: i32,
    titulo: Option<String>,
    texto: Option<String>,
}

impl From<EditarRespuestaDto> for CambiarRespuesta {
    fn from(d: EditarRespuestaDto) -> Self {
        Self {
            version: Version(d.version),
            titulo: d.titulo,
            texto: d.texto,
        }
    }
}
