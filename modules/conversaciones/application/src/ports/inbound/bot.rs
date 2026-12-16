//! Puerto de entrada del bot externo: lo que registra y pide. No recibe un actor sino la [`CuentaBot`] ya autenticada por la capa
//! HTTP: cada cuenta es de UN número, y de él salen la empresa y la línea con las que trabaja (la empresa de la ruta tiene que
//! ser la suya; cualquier otra cosa es 404). Todo lo que hace queda en la auditoría como `sistema`. La cola de salida es
//! [`conversaciones_api::SalidaDeMensajes`].

use crate::use_cases::ErrorChats;
use crate::vista::{ChatEstadoVista, EntranteRegistrado};
use conversaciones_api::{Entrega, MensajeParaEnviar};
use kernel::{ConversacionId, CuentaBot, EmpresaId, MensajeId};
use std::future::Future;
use time::OffsetDateTime;

/// Un mensaje que llegó del contacto, tal como lo reporta el bot.
#[derive(Debug, Clone)]
pub struct EntranteDelBot {
    /// El teléfono de la persona (E.164); con él se busca o se crea su contacto.
    pub telefono_contacto: String,
    /// `cliente` (por defecto) o `contratacion`; solo importa si el mensaje abre un chat.
    pub tema: Option<String>,
    pub tipo: String,
    pub contenido: Option<String>,
    pub id_externo: String,
    pub enviado_en: Option<OffsetDateTime>,
}

/// Un mensaje que dijo el propio bot en un chat.
#[derive(Debug, Clone)]
pub struct MensajeDelBot {
    pub tipo: String,
    pub contenido: Option<String>,
    pub id_externo: String,
    pub enviado_en: Option<OffsetDateTime>,
}

/// El bot pide que una persona atienda el chat.
#[derive(Debug, Clone)]
pub struct PedirPaseDelBot {
    pub motivo: String,
    pub resumen: Option<String>,
}

/// Todo lo que el bot registra o pide. Lo implementa [`crate::ServicioComandosBot`].
pub trait ComandosBot: Send + Sync {
    /// Registra el mensaje del contacto: busca o crea su contacto, abre el chat si no hay uno abierto y guarda el mensaje.
    /// Idempotente por `id_externo`.
    fn recibir_mensaje(
        &self,
        cuenta: &CuentaBot,
        empresa: EmpresaId,
        datos: EntranteDelBot,
    ) -> impl Future<Output = Result<EntranteRegistrado, ErrorChats>> + Send;
    /// Registra un mensaje que dijo el bot. Idempotente por `id_externo`; devuelve el id del mensaje y si ya estaba.
    fn registrar_mensaje_del_bot(
        &self,
        cuenta: &CuentaBot,
        empresa: EmpresaId,
        chat: ConversacionId,
        datos: MensajeDelBot,
    ) -> impl Future<Output = Result<(MensajeId, bool), ErrorChats>> + Send;
    /// Pide el pase a una persona: el chat pasa de `bot` a `esperando`.
    fn pedir_pase(
        &self,
        cuenta: &CuentaBot,
        empresa: EmpresaId,
        chat: ConversacionId,
        datos: PedirPaseDelBot,
    ) -> impl Future<Output = Result<ChatEstadoVista, ErrorChats>> + Send;
    /// Guarda la calificación de la IA (temperatura y razón); la vigente es la última.
    fn calificar(
        &self,
        cuenta: &CuentaBot,
        empresa: EmpresaId,
        chat: ConversacionId,
        temperatura: &str,
        razon: &str,
    ) -> impl Future<Output = Result<(), ErrorChats>> + Send;
    /// Lee la cola de salida con arriendo: hasta `limite` mensajes del equipo por enviar (el lote por defecto si no dice
    /// cuántos). Es lo mismo que [`conversaciones_api::SalidaDeMensajes::arrendar`], pero con los errores del módulo.
    fn arrendar_salida(
        &self,
        cuenta: &CuentaBot,
        empresa: EmpresaId,
        limite: Option<u16>,
    ) -> impl Future<Output = Result<Vec<MensajeParaEnviar>, ErrorChats>> + Send;
    /// Confirma la entrega de un mensaje del equipo con el estado como texto (`enviado`, `entregado`, `leido` o `fallido`) y,
    /// la primera vez, el id que le dio WhatsApp. Devuelve el estado en que quedó.
    fn confirmar_entrega(
        &self,
        cuenta: &CuentaBot,
        empresa: EmpresaId,
        mensaje: MensajeId,
        estado: &str,
        id_externo: Option<&str>,
    ) -> impl Future<Output = Result<Entrega, ErrorChats>> + Send;
}
