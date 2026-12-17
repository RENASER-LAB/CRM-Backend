//! Puerto de entrada de la administración: lo que da de alta y edita el Administrador (`chats:administrar`). Datos simples; el
//! caso de uso los valida (ARCH-03). Editar exige la `version` que se leyó; lo que no viene no cambia y, en lo que puede
//! quedar vacío, `Some(None)` lo vacía.

use crate::use_cases::ErrorChats;
use crate::vista::{CanalVista, LineaVista, PlantillaVista, RespuestaRapidaVista};
use kernel::{Actor, CanalId, EmpresaId, MarcaId, PlantillaId, UsuarioId, Version};
use std::future::Future;
use uuid::Uuid;

/// Un número nuevo.
#[derive(Debug, Clone)]
pub struct DatosLinea {
    pub nombre: String,
    pub telefono: String,
    pub marca_id: Option<Uuid>,
    pub responsable_id: Option<UsuarioId>,
    pub client_id: Option<String>,
    pub usos: Vec<String>,
}

/// Lo que cambia de un número.
#[derive(Debug, Clone)]
pub struct CambiarLinea {
    pub version: Version,
    pub nombre: Option<String>,
    pub marca_id: Option<Option<Uuid>>,
    pub responsable_id: Option<Option<UsuarioId>>,
    pub client_id: Option<Option<String>>,
    pub usos: Option<Vec<String>>,
}

/// Un canal de una red social nuevo. La plataforma llega como texto: el dominio la valida.
#[derive(Debug, Clone)]
pub struct DatosCanal {
    pub plataforma: String,
    pub nombre: String,
    pub id_externo: String,
    pub marca_id: Option<MarcaId>,
    pub requiere_autorizacion: bool,
}

/// Lo que cambia de un canal.
#[derive(Debug, Clone)]
pub struct CambiarCanal {
    pub version: Version,
    pub nombre: Option<String>,
    pub marca_id: Option<Option<MarcaId>>,
    pub estado: Option<String>,
    pub requiere_autorizacion: Option<bool>,
}

/// Una plantilla nueva.
#[derive(Debug, Clone)]
pub struct DatosPlantilla {
    pub linea_id: CanalId,
    pub nombre: String,
    pub idioma: String,
    pub categoria: String,
    pub cuerpo: String,
    pub estado_meta: Option<String>,
}

/// Lo que cambia de una plantilla.
#[derive(Debug, Clone)]
pub struct CambiarPlantilla {
    pub version: Version,
    pub nombre: Option<String>,
    pub idioma: Option<String>,
    pub categoria: Option<String>,
    pub cuerpo: Option<String>,
    pub estado_meta: Option<String>,
}

/// Una respuesta rápida nueva.
#[derive(Debug, Clone)]
pub struct DatosRespuesta {
    pub titulo: String,
    pub texto: String,
}

/// Lo que cambia de una respuesta rápida.
#[derive(Debug, Clone)]
pub struct CambiarRespuesta {
    pub version: Version,
    pub titulo: Option<String>,
    pub texto: Option<String>,
}

/// Todo lo que da de alta y edita el Administrador, siempre en nombre de un [`Actor`] con `chats:administrar` (ARCH-02). Lo
/// implementa [`crate::ServicioAdministracionChats`] y lo llaman los `POST` y `PATCH` del adaptador HTTP.
pub trait AdministrarChats: Send + Sync {
    fn crear_linea(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: DatosLinea,
    ) -> impl Future<Output = Result<LineaVista, ErrorChats>> + Send;
    fn editar_linea(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        linea: CanalId,
        datos: CambiarLinea,
    ) -> impl Future<Output = Result<LineaVista, ErrorChats>> + Send;
    fn crear_canal(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: DatosCanal,
    ) -> impl Future<Output = Result<CanalVista, ErrorChats>> + Send;
    fn editar_canal(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        canal: CanalId,
        datos: CambiarCanal,
    ) -> impl Future<Output = Result<CanalVista, ErrorChats>> + Send;
    fn crear_plantilla(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: DatosPlantilla,
    ) -> impl Future<Output = Result<PlantillaVista, ErrorChats>> + Send;
    fn editar_plantilla(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        plantilla: PlantillaId,
        datos: CambiarPlantilla,
    ) -> impl Future<Output = Result<PlantillaVista, ErrorChats>> + Send;
    fn crear_respuesta_rapida(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: DatosRespuesta,
    ) -> impl Future<Output = Result<RespuestaRapidaVista, ErrorChats>> + Send;
    fn editar_respuesta_rapida(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        respuesta: Uuid,
        datos: CambiarRespuesta,
    ) -> impl Future<Output = Result<RespuestaRapidaVista, ErrorChats>> + Send;
}
