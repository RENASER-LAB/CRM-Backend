//! Puertos de salida de los comandos: cargar un chat, guardar lo que cambia y devolver cómo quedó. Cada método que cambia
//! algo recibe el [`Autor`] y deja su fila de auditoría en la MISMA transacción: si el cambio falla no queda fila, y si la
//! fila falla no se guarda el cambio (017-R16).

use crate::vista::EntranteRegistrado;
use conversaciones_api::{ConfirmacionDeEntrega, Entrega, MensajeParaEnviar};
use conversaciones_domain::{
    Cambio, Conversacion, IdExterno, MensajeDelEquipo, MensajeNuevo, Nota, NuevaCalificacion, Plantilla,
    TelefonoDeLinea, Tema,
};
use kernel::{
    Autor, CanalId, ContactoId, ConversacionId, EmpresaId, ErrorAlmacen, MensajeId, PlantillaId, UsuarioId,
    Version,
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
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Un chat leído para cambiarlo, con quién responde su número (lo necesita `tomar`).
#[derive(Debug, Clone)]
pub struct ChatCargado {
    pub conversacion: Conversacion,
    pub responsable: Option<UsuarioId>,
}

/// Leer un chat para aplicarle una transición del dominio.
pub trait CargarChat: Send + Sync {
    /// El chat con su responsable, o `None` si no es de la empresa.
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

/// Lo que se sabe de un mensaje entrante antes de crear el contacto: si la línea existe y si el mensaje ya estaba.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reconocido {
    pub linea: Option<CanalId>,
    pub existente: Option<(ConversacionId, MensajeId)>,
}

/// Reconocer un mensaje entrante sin escribir nada.
pub trait ReconocerEntrante: Send + Sync {
    /// Busca la línea por su teléfono y el mensaje por su `id_externo`, en una sola lectura.
    fn reconocer(
        &self,
        empresa: EmpresaId,
        linea: &TelefonoDeLinea,
        id_externo: &IdExterno,
    ) -> impl Future<Output = Result<Reconocido, ErrorAlmacen>> + Send;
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
    /// y si ya estaba. [`ErrorGuardar::NoExiste`] si el chat no es de la empresa.
    fn guardar_mensaje_del_bot(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        conversacion: ConversacionId,
        mensaje: &MensajeNuevo,
    ) -> impl Future<Output = Result<(MensajeId, bool), ErrorGuardar>> + Send;
}

/// Guardar la calificación de la IA.
pub trait GuardarCalificacion: Send + Sync {
    /// Agrega una fila a las calificaciones del chat (la vigente es la última) y su auditoría.
    /// [`ErrorGuardar::NoExiste`] si el chat no es de la empresa.
    fn guardar_calificacion(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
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
        limite: u16,
    ) -> impl Future<Output = Result<Vec<MensajeParaEnviar>, ErrorAlmacen>> + Send;

    /// Confirma la entrega: cambia el estado del mensaje solo hacia adelante, cierra su salida y guarda el `id_externo` si
    /// viene. Devuelve el estado en que quedó. [`ErrorGuardar::NoExiste`] si el mensaje no es del equipo o de la empresa.
    fn confirmar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        mensaje: MensajeId,
        confirmacion: &ConfirmacionDeEntrega,
    ) -> impl Future<Output = Result<Entrega, ErrorGuardar>> + Send;
}
