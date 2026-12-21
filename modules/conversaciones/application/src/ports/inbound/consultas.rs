//! Puerto de entrada de las consultas del equipo: lo que solo lee la bandeja y devuelve vistas.

use crate::use_cases::ErrorChats;
use crate::vista::{
    AsesorVista, CanalVista, ChatDetalleVista, ChatResumenVista, LineaVista, PlantillaVista,
    RespuestaRapidaVista,
};
use conversaciones_domain::CursorBandeja;
use kernel::{Actor, CanalId, ConversacionId, EmpresaId, MarcaId, Pagina};
use std::future::Future;

/// Cómo filtrar y paginar la bandeja. Los textos llegan tal cual los mandó el cliente: el caso de uso los interpreta.
#[derive(Debug, Clone, Default)]
pub struct FiltroBandeja {
    pub linea: Option<CanalId>,
    pub seccion: Option<String>,
    pub q: Option<String>,
    pub despues: Option<String>,
    pub limite: Option<u16>,
}

/// Qué canales listar. La plataforma llega como texto: el caso de uso la valida.
#[derive(Debug, Clone, Default)]
pub struct FiltroDeCanales {
    pub plataforma: Option<String>,
    pub marca_id: Option<MarcaId>,
}

/// Qué página de mensajes de un chat pedir: cuántos y desde dónde (el cursor `anteriores` de la página anterior).
#[derive(Debug, Clone, Default)]
pub struct VerChat {
    pub mensajes_limite: Option<u16>,
    pub antes: Option<String>,
}

/// Todo lo que lee de los chats de una empresa, siempre en nombre de un actor cuyo permiso decide el caso de uso (ARCH-02).
/// Lo implementa [`crate::ServicioConsultasChats`] y lo llaman los `GET` del adaptador HTTP.
pub trait ConsultasChats: Send + Sync {
    /// Los números de la empresa con sus chats en espera.
    fn lineas(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Vec<LineaVista>, ErrorChats>> + Send;
    /// Los canales de la empresa, de cualquier plataforma. Es de quien administra: pide `chats:administrar`, no `chats:ver`.
    fn canales(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        filtro: FiltroDeCanales,
    ) -> impl Future<Output = Result<Vec<CanalVista>, ErrorChats>> + Send;
    /// Una página de la bandeja.
    fn listar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        filtro: FiltroBandeja,
    ) -> impl Future<Output = Result<Pagina<ChatResumenVista, CursorBandeja>, ErrorChats>> + Send;
    /// Un chat con sus mensajes por página.
    fn ver(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        chat: ConversacionId,
        pagina: VerChat,
    ) -> impl Future<Output = Result<ChatDetalleVista, ErrorChats>> + Send;
    /// Las personas a las que se les puede pasar un chat: activas y con `chats:atender`. Con `chat`, solo las que ven la marca de
    /// ese chat (un chat que el actor no ve es 404).
    fn asesores(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        chat: Option<ConversacionId>,
    ) -> impl Future<Output = Result<Vec<AsesorVista>, ErrorChats>> + Send;
    /// Los textos listos para responder.
    fn respuestas_rapidas(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Vec<RespuestaRapidaVista>, ErrorChats>> + Send;
    /// Las plantillas de WhatsApp, de un número o de todos.
    fn plantillas(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        linea: Option<CanalId>,
    ) -> impl Future<Output = Result<Vec<PlantillaVista>, ErrorChats>> + Send;
}
