//! Puertos de salida de los comandos: cargar un chat, guardar lo que cambia y devolver cómo quedó. Cada método que cambia
//! algo recibe el [`Autor`] y deja su fila de auditoría en la MISMA transacción: si el cambio falla no queda fila, y si la
//! fila falla no se guarda el cambio (017-R16).

use crate::vista::{CanalVista, EntranteRegistrado, LineaVista, PlantillaVista, RespuestaRapidaVista};
use conversaciones_api::{ConfirmacionDeEntrega, Entrega, MensajeParaEnviar};
use conversaciones_domain::{
    Cambio, CambiosCanal, CambiosLinea, CambiosPlantilla, CambiosRespuesta, Conversacion, EstadoEntrega,
    IdExterno, MensajeDelEquipo, MensajeNuevo, Nota, NuevaCalificacion, NuevaLinea, NuevaPlantilla,
    NuevaRespuesta, NuevoCanal, Plantilla, Tema, TipoMensaje,
};
use kernel::{
    Autor, CanalId, ContactoId, ConversacionId, EmpresaId, ErrorAlmacen, MarcaId, MarcasVisibles, MensajeId,
    PlantillaId, UsuarioId, Version,
};
use std::future::Future;
use time::OffsetDateTime;
use uuid::Uuid;

/// Por qué no se pudo guardar.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorGuardar {
    /// El chat cambió desde que se leyó: otra persona lo tomó, lo pasó o lo resolvió antes.
    #[error("el chat cambió desde que se leyó")]
    ConflictoVersion,
    /// El chat o el mensaje no existe en la empresa.
    #[error("no existe en la empresa")]
    NoExiste,
    /// La empresa no tiene un número de WhatsApp con ese teléfono.
    #[error("la empresa no tiene esa línea")]
    LineaNoExiste,
    /// El `id_externo` ya es de otro mensaje.
    #[error("el id externo ya es de otro mensaje")]
    IdExternoRepetido,
    /// Ya hay otro con ese valor: el teléfono o el `client_id` de un número, o el nombre de una plantilla en su número.
    #[error("ya existe otro con ese {0}")]
    YaExiste(&'static str),
    /// El valor repetido (el teléfono de un número o la cuenta de un canal) ya es de OTRA empresa. El almacén
    /// lo distingue de [`Self::YaExiste`] con la seguridad por fila puesta; el caso de uso decide a quién se le dice (issue #28).
    #[error("ese {0} ya es de otra empresa")]
    EnOtraEmpresa(&'static str),
    /// La marca no existe en la empresa (la clave foránea de `canales.marca_id` la rechazó).
    #[error("la marca no existe en la empresa")]
    MarcaNoExiste,
    /// El canal es de WhatsApp: su nombre y su marca se editan por la línea (spec 026, D6).
    #[error("el canal es de WhatsApp")]
    CanalDeWhatsapp,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Un chat leído para cambiarlo, con quién responde su número (lo necesita `tomar`) y la marca de ese número (spec 028): el caso de
/// uso oculta (404) el chat de una marca que quien actúa no ve.
#[derive(Debug, Clone)]
pub struct ChatCargado {
    pub conversacion: Conversacion,
    pub responsable: Option<UsuarioId>,
    /// La marca del número del chat; `None` si el número no tiene (lo ve todo el que atiende chats) o el chat no es de un número.
    pub marca: Option<MarcaId>,
}

/// Leer un chat para aplicarle una transición del dominio.
pub trait CargarChat: Send + Sync {
    /// El chat con su responsable y la marca de su número, o `None` si no es de la empresa.
    fn cargar(
        &self,
        empresa: EmpresaId,
        chat: ConversacionId,
    ) -> impl Future<Output = Result<Option<ChatCargado>, ErrorAlmacen>> + Send;
}

/// Leer una plantilla para ver si se puede mandar.
pub trait CargarPlantilla: Send + Sync {
    /// La plantilla de la empresa, o `None` si no existe o es de otra.
    fn plantilla(
        &self,
        empresa: EmpresaId,
        plantilla: PlantillaId,
    ) -> impl Future<Output = Result<Option<Plantilla>, ErrorAlmacen>> + Send;
}

/// Guardar una transición del chat (tomar, pasar, devolver, resolver, pedir el pase).
pub trait GuardarCambio: Send + Sync {
    /// Guarda cómo quedó el chat (estado, asesor, motivo de cierre) solo si su versión sigue siendo la que se leyó, sube la
    /// versión, anota el pase si lo hay y deja la fila de auditoría de `cambio.accion`, todo en una transacción. Devuelve
    /// la versión nueva; [`ErrorGuardar::ConflictoVersion`] si el chat cambió.
    fn guardar_cambio(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        conversacion: &Conversacion,
        cambio: &Cambio,
    ) -> impl Future<Output = Result<Version, ErrorGuardar>> + Send;
}

/// El mensaje del equipo ya guardado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MensajeGuardado {
    pub id: MensajeId,
    pub enviado_en: OffsetDateTime,
}

/// Guardar la respuesta del equipo.
pub trait GuardarRespuesta: Send + Sync {
    /// En una transacción: inserta el mensaje (`equipo`, `desde = crm`), su fila `pendiente` en la cola de salida y la fila de
    /// auditoría, y marca el chat como leído hasta ahora. Exige que el chat siga con esa persona: si no,
    /// [`ErrorGuardar::ConflictoVersion`].
    fn guardar_respuesta(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        conversacion: &Conversacion,
        mensaje: &MensajeDelEquipo,
    ) -> impl Future<Output = Result<MensajeGuardado, ErrorGuardar>> + Send;
}

/// La nota ya guardada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotaGuardada {
    pub id: Uuid,
    pub creado_en: OffsetDateTime,
}

/// Guardar un apunte del equipo.
pub trait GuardarNota: Send + Sync {
    /// Guarda la nota de `por` sobre `contacto`, desde el chat dado, y su fila de auditoría (sin el texto), en una
    /// transacción.
    fn guardar_nota(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        conversacion: ConversacionId,
        contacto: ContactoId,
        por: UsuarioId,
        nota: &Nota,
    ) -> impl Future<Output = Result<NotaGuardada, ErrorGuardar>> + Send;
}

/// El número con el que trabaja una cuenta de servicio del bot: de qué empresa es, cuál es su línea y su teléfono.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineaDelBot {
    pub empresa: EmpresaId,
    pub linea: CanalId,
    pub telefono: String,
}

/// Saber de qué número es una cuenta de servicio del bot.
pub trait CuentasDelBot: Send + Sync {
    /// El número cuyo `client_id` es ese, o `None` si ningún número tiene esa cuenta. No decide permisos: lee lo que el
    /// Administrador dio de alta.
    fn de_cliente(
        &self,
        cliente: &str,
    ) -> impl Future<Output = Result<Option<LineaDelBot>, ErrorAlmacen>> + Send;
}

/// Reconocer un mensaje entrante sin escribir nada.
pub trait ReconocerEntrante: Send + Sync {
    /// Busca, entre los mensajes de esa línea, el que tiene ese `id_externo`: su chat y su id.
    fn reconocer(
        &self,
        empresa: EmpresaId,
        linea: CanalId,
        id_externo: &IdExterno,
    ) -> impl Future<Output = Result<Option<(ConversacionId, MensajeId)>, ErrorAlmacen>> + Send;
}

/// Un mensaje entrante listo para guardarse, con su contacto ya resuelto.
#[derive(Debug, Clone)]
pub struct EntranteAGuardar {
    pub linea: CanalId,
    pub contacto: ContactoId,
    pub contacto_nombre: Option<String>,
    pub contacto_telefono: Option<String>,
    pub tema: Tema,
    pub mensaje: MensajeNuevo,
}

/// Guardar el mensaje del contacto.
pub trait GuardarEntrante: Send + Sync {
    /// En una transacción: abre el chat del contacto en esa línea si no hay uno abierto (o usa el abierto), guarda el
    /// mensaje (`ON CONFLICT` por `id_externo`: si ya estaba, no cambia nada y lo dice), sube las fechas del último mensaje,
    /// copia el nombre y el teléfono del contacto y deja la auditoría.
    fn guardar_entrante(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        entrante: &EntranteAGuardar,
    ) -> impl Future<Output = Result<EntranteRegistrado, ErrorGuardar>> + Send;
}

/// Guardar un mensaje que dijo el bot.
pub trait GuardarMensajeDelBot: Send + Sync {
    /// Guarda el mensaje (`ia`) en el chat, idempotente por `id_externo`, y sube la fecha del último mensaje. Devuelve su id
    /// y si ya estaba. [`ErrorGuardar::NoExiste`] si el chat no es de la empresa y de esa línea.
    fn guardar_mensaje_del_bot(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        linea: CanalId,
        conversacion: ConversacionId,
        mensaje: &MensajeNuevo,
    ) -> impl Future<Output = Result<(MensajeId, bool), ErrorGuardar>> + Send;
}

/// Guardar la calificación de la IA.
pub trait GuardarCalificacion: Send + Sync {
    /// Agrega una fila a las calificaciones del chat (la vigente es la última) y su auditoría.
    /// [`ErrorGuardar::NoExiste`] si el chat no es de la empresa y de esa línea.
    fn guardar_calificacion(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        linea: CanalId,
        conversacion: ConversacionId,
        calificacion: &NuevaCalificacion,
    ) -> impl Future<Output = Result<(), ErrorGuardar>> + Send;
}

/// La cola de salida de la empresa (la parte de escritura de [`conversaciones_api::SalidaDeMensajes`]).
pub trait ColaDeSalida: Send + Sync {
    /// Arrienda hasta `limite` mensajes y pasa a fallidos los que ya agotaron sus arriendos, en una sola sentencia; anota
    /// `arrendar` solo si arrendó algo.
    fn arrendar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        linea: CanalId,
        limite: u16,
    ) -> impl Future<Output = Result<Vec<MensajeParaEnviar>, ErrorAlmacen>> + Send;

    /// Confirma la entrega: cambia el estado del mensaje solo hacia adelante, cierra su salida y guarda el `id_externo` si
    /// viene. Devuelve el estado en que quedó. [`ErrorGuardar::NoExiste`] si el mensaje no es del equipo o de la empresa.
    fn confirmar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        linea: CanalId,
        mensaje: MensajeId,
        confirmacion: &ConfirmacionDeEntrega,
    ) -> impl Future<Output = Result<Entrega, ErrorGuardar>> + Send;
}

/// Un mensaje del equipo leído para reenviarlo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MensajeCargado {
    pub id: MensajeId,
    pub conversacion: ConversacionId,
    pub autor: Option<UsuarioId>,
    pub tipo: TipoMensaje,
    pub contenido: Option<String>,
    pub plantilla: Option<PlantillaId>,
    pub entrega: Option<EstadoEntrega>,
    pub enviado_en: OffsetDateTime,
}

/// Leer un mensaje del equipo para decidir si se reenvía.
pub trait CargarMensaje: Send + Sync {
    /// El mensaje del equipo de la empresa, o `None` si no existe, es de otra empresa o no es del equipo.
    fn mensaje(
        &self,
        empresa: EmpresaId,
        mensaje: MensajeId,
    ) -> impl Future<Output = Result<Option<MensajeCargado>, ErrorAlmacen>> + Send;
}

/// Volver a poner en la cola de salida un mensaje fallido.
pub trait GuardarReenvio: Send + Sync {
    /// En una transacción: deja el mensaje sin estado de entrega y su salida `pendiente` con los intentos en cero, solo si
    /// sigue `fallido`, su chat sigue en `equipo` con `persona` como asesor y, si es una plantilla, sigue aprobada y es del número
    /// del chat; si no, [`ErrorGuardar::ConflictoVersion`]. Anota `reenviar`.
    fn guardar_reenvio(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        persona: UsuarioId,
        mensaje: MensajeId,
    ) -> impl Future<Output = Result<(), ErrorGuardar>> + Send;
}

/// Marcar un chat como leído.
pub trait GuardarLectura: Send + Sync {
    /// Sube `leida_hasta` del chat a ahora y anota `marcar_leido`, en una transacción. [`ErrorGuardar::NoExiste`] si el chat no
    /// es de la empresa o es de un número de una marca que no está en `marcas` (el filtro va dentro del `UPDATE`: no carga el chat).
    fn marcar_leido(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        marcas: &MarcasVisibles,
        conversacion: ConversacionId,
    ) -> impl Future<Output = Result<(), ErrorGuardar>> + Send;
}

/// Dar de alta y editar números de WhatsApp. Cada método deja su fila de auditoría en la MISMA transacción.
pub trait GuardarLinea: Send + Sync {
    /// Crea el número (canal, línea y usos) y devuelve cómo quedó. [`ErrorGuardar::YaExiste`] si el teléfono ya es de otro
    /// número de la empresa y [`ErrorGuardar::EnOtraEmpresa`] si es de una ajena (el `client_id` repetido sigue siendo `YaExiste`).
    fn crear_linea(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        nueva: &NuevaLinea,
    ) -> impl Future<Output = Result<LineaVista, ErrorGuardar>> + Send;
    /// Cambia el número solo si su versión es la que se leyó. [`ErrorGuardar::NoExiste`] si no es de la empresa y
    /// [`ErrorGuardar::ConflictoVersion`] si cambió desde que se leyó.
    fn editar_linea(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        linea: CanalId,
        version: Version,
        cambios: &CambiosLinea,
    ) -> impl Future<Output = Result<LineaVista, ErrorGuardar>> + Send;
}

/// Dar de alta y editar los canales de redes sociales (spec 026). Cada método deja su fila de auditoría en la MISMA transacción.
pub trait GuardarCanal: Send + Sync {
    /// Crea el canal (nace `conectado`) y devuelve cómo quedó. [`ErrorGuardar::YaExiste`] si la plataforma y el `id_externo` ya
    /// son de otro canal de la empresa, [`ErrorGuardar::EnOtraEmpresa`] si son de una ajena y [`ErrorGuardar::MarcaNoExiste`] si la marca no es de la empresa.
    fn crear_canal(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        nuevo: &NuevoCanal,
    ) -> impl Future<Output = Result<CanalVista, ErrorGuardar>> + Send;
    /// Cambia el canal solo si su versión es la que se leyó. [`ErrorGuardar::NoExiste`] si no es de la empresa,
    /// [`ErrorGuardar::CanalDeWhatsapp`] si es de WhatsApp, [`ErrorGuardar::ConflictoVersion`] si cambió desde que se leyó y
    /// [`ErrorGuardar::MarcaNoExiste`] si la marca no es de la empresa.
    fn editar_canal(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        canal: CanalId,
        version: Version,
        cambios: &CambiosCanal,
    ) -> impl Future<Output = Result<CanalVista, ErrorGuardar>> + Send;
}

/// Dar de alta y editar plantillas de WhatsApp.
pub trait GuardarPlantilla: Send + Sync {
    /// Crea la plantilla en su número. [`ErrorGuardar::LineaNoExiste`] si el número no es de la empresa y
    /// [`ErrorGuardar::YaExiste`] si ya hay una con ese nombre e idioma en el número.
    fn crear_plantilla(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        nueva: &NuevaPlantilla,
    ) -> impl Future<Output = Result<PlantillaVista, ErrorGuardar>> + Send;
    /// Cambia la plantilla solo si su versión es la que se leyó.
    fn editar_plantilla(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        plantilla: PlantillaId,
        version: Version,
        cambios: &CambiosPlantilla,
    ) -> impl Future<Output = Result<PlantillaVista, ErrorGuardar>> + Send;
}

/// Dar de alta y editar respuestas rápidas.
pub trait GuardarRespuestaRapida: Send + Sync {
    /// Crea la respuesta rápida de la empresa.
    fn crear_respuesta_rapida(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        nueva: &NuevaRespuesta,
    ) -> impl Future<Output = Result<RespuestaRapidaVista, ErrorGuardar>> + Send;
    /// Cambia la respuesta solo si su versión es la que se leyó.
    fn editar_respuesta_rapida(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        respuesta: Uuid,
        version: Version,
        cambios: &CambiosRespuesta,
    ) -> impl Future<Output = Result<RespuestaRapidaVista, ErrorGuardar>> + Send;
}
