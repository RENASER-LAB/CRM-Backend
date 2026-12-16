//! Puerto de entrada de los comandos del equipo: lo que cambia un chat en nombre de una persona. Datos simples; el caso de
//! uso los valida (ARCH-03).

use crate::use_cases::ErrorChats;
use crate::vista::{ChatEstadoVista, MensajeVista, NotaVista};
use kernel::{Actor, ConversacionId, EmpresaId, MensajeId, PlantillaId, UsuarioId};
use std::future::Future;

/// Responder: un texto libre o una plantilla (uno solo de los dos).
#[derive(Debug, Clone)]
pub struct ResponderChat {
    pub contenido: Option<String>,
    pub plantilla_id: Option<PlantillaId>,
}

/// Pasar el chat a otra persona del equipo, con la nota de por qué.
#[derive(Debug, Clone)]
pub struct PasarChat {
    pub a: UsuarioId,
    pub nota: String,
}

/// Resolver el chat, con su motivo (`inscrito`, `no_interesa`, `no_responde` o `bot`).
#[derive(Debug, Clone)]
pub struct ResolverChat {
    pub motivo: String,
}

/// Un apunte del equipo sobre la persona del chat.
#[derive(Debug, Clone)]
pub struct Anotar {
    pub texto: String,
}

/// Todo lo que cambia los chats de una empresa en nombre de una persona, cuyo permiso decide el caso de uso (ARCH-02). Lo
/// implementa [`crate::ServicioComandosChats`] y lo llaman los `POST` del adaptador HTTP.
pub trait ComandosChats: Send + Sync {
    /// Toma el chat: pasa a `equipo` con la persona como asesor.
    fn tomar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        chat: ConversacionId,
    ) -> impl Future<Output = Result<ChatEstadoVista, ErrorChats>> + Send;
    /// Responde en el chat; el mensaje queda en la cola de salida.
    fn responder(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        chat: ConversacionId,
        datos: ResponderChat,
    ) -> impl Future<Output = Result<MensajeVista, ErrorChats>> + Send;
    /// Pasa el chat a otra persona del equipo.
    fn pasar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        chat: ConversacionId,
        datos: PasarChat,
    ) -> impl Future<Output = Result<ChatEstadoVista, ErrorChats>> + Send;
    /// Devuelve el chat al bot.
    fn devolver_al_bot(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        chat: ConversacionId,
    ) -> impl Future<Output = Result<ChatEstadoVista, ErrorChats>> + Send;
    /// Resuelve el chat con su motivo.
    fn resolver(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        chat: ConversacionId,
        datos: ResolverChat,
    ) -> impl Future<Output = Result<ChatEstadoVista, ErrorChats>> + Send;
    /// Marca el chat como leído hasta ahora.
    fn marcar_leido(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        chat: ConversacionId,
    ) -> impl Future<Output = Result<(), ErrorChats>> + Send;
    /// Vuelve a poner en la cola de salida un mensaje que quedó fallido.
    fn reenviar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        mensaje: MensajeId,
    ) -> impl Future<Output = Result<MensajeVista, ErrorChats>> + Send;
    /// Guarda una nota sobre la persona del chat.
    fn anotar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        chat: ConversacionId,
        datos: Anotar,
    ) -> impl Future<Output = Result<NotaVista, ErrorChats>> + Send;
}
