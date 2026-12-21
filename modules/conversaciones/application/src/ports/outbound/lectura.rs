//! Puertos de salida de las consultas: leer la bandeja ya armada como vistas, sin pasar por las entidades del dominio. Los que
//! leen algo con marca (números, chats y plantillas) reciben las [`MarcasVisibles`] de quien pregunta y las aplican dentro del SQL
//! (spec 028): lo de una marca que no ve no existe para esa persona. Un número sin marca lo ve cualquiera.

use crate::vista::{
    CanalVista, ChatDetalleVista, ChatResumenVista, LineaVista, PlantillaVista, RespuestaRapidaVista,
};
use conversaciones_api::Plataforma;
use conversaciones_domain::{Busqueda, CursorBandeja, CursorMensajes, EstadoConversacion};
use kernel::{CanalId, ConversacionId, EmpresaId, ErrorAlmacen, Limite, MarcaId, MarcasVisibles};
use std::future::Future;

/// Qué chats de la bandeja pedir.
#[derive(Debug, Clone)]
pub struct FiltroLectura {
    pub linea: Option<CanalId>,
    pub estado: Option<EstadoConversacion>,
    pub busqueda: Option<Busqueda>,
    pub despues: Option<CursorBandeja>,
    pub limite: Limite,
    /// Las marcas que ve quien pregunta: solo trae los chats de números de esas marcas (o sin marca).
    pub marcas: MarcasVisibles,
}

/// Qué canales pedir: de una plataforma, de una marca o de toda la empresa.
#[derive(Debug, Clone, Copy, Default)]
pub struct FiltroCanales {
    pub plataforma: Option<Plataforma>,
    pub marca: Option<MarcaId>,
}

/// Los canales de la empresa, de cualquier plataforma (spec 026).
pub trait LeerCanales: Send + Sync {
    /// Hasta 200 canales, por plataforma y nombre, con el filtro que se diga.
    fn canales(
        &self,
        empresa: EmpresaId,
        filtro: FiltroCanales,
    ) -> impl Future<Output = Result<Vec<CanalVista>, ErrorAlmacen>> + Send;
}

/// Los números de la empresa.
pub trait LeerLineas: Send + Sync {
    /// Los números con su responsable, sus usos y cuántos chats esperan en cada uno, ordenados por nombre; solo los sin marca y
    /// los de las `marcas` que ve quien pregunta.
    fn lineas(
        &self,
        empresa: EmpresaId,
        marcas: &MarcasVisibles,
    ) -> impl Future<Output = Result<Vec<LineaVista>, ErrorAlmacen>> + Send;
}

/// La bandeja de chats.
pub trait LeerBandeja: Send + Sync {
    /// Hasta `limite + 1` chats en el orden de la bandeja (esperando, equipo, resueltos; dentro de cada uno, el de
    /// mensaje más reciente primero), después del cursor.
    fn bandeja(
        &self,
        empresa: EmpresaId,
        filtro: &FiltroLectura,
    ) -> impl Future<Output = Result<Vec<ChatResumenVista>, ErrorAlmacen>> + Send;
}

/// La marca de un chat, que es la de su número (spec 028). `marca` es `None` si el número no tiene marca.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarcaDelChat {
    pub marca: Option<MarcaId>,
}

/// Un chat completo.
pub trait LeerChat: Send + Sync {
    /// El chat con una página de sus mensajes (los `limite` más nuevos anteriores a `antes`), sus pases y
    /// las notas de la persona; `None` si no es de la empresa o si es de un número de una marca que no están en `marcas`.
    fn chat(
        &self,
        empresa: EmpresaId,
        marcas: &MarcasVisibles,
        chat: ConversacionId,
        mensajes: Limite,
        antes: Option<CursorMensajes>,
    ) -> impl Future<Output = Result<Option<ChatDetalleVista>, ErrorAlmacen>> + Send;

    /// Solo la marca del chat, sin sus mensajes: `None` si el chat no es de la empresa o es de una marca que no ve quien pregunta
    /// (`marcas`, aplicadas dentro del SQL como en [`LeerChat::chat`]). Sirve para saber a quién se le puede pasar.
    fn marca_del_chat(
        &self,
        empresa: EmpresaId,
        marcas: &MarcasVisibles,
        chat: ConversacionId,
    ) -> impl Future<Output = Result<Option<MarcaDelChat>, ErrorAlmacen>> + Send;
}

/// Las respuestas rápidas de la empresa.
pub trait LeerRespuestasRapidas: Send + Sync {
    /// Hasta 200, por título.
    fn respuestas_rapidas(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Vec<RespuestaRapidaVista>, ErrorAlmacen>> + Send;
}

/// Las plantillas de WhatsApp de la empresa.
pub trait LeerPlantillas: Send + Sync {
    /// Hasta 200, por nombre; de un número o de todos, solo de números sin marca o de las `marcas` que ve quien pregunta.
    fn plantillas(
        &self,
        empresa: EmpresaId,
        marcas: &MarcasVisibles,
        linea: Option<CanalId>,
    ) -> impl Future<Output = Result<Vec<PlantillaVista>, ErrorAlmacen>> + Send;
}
