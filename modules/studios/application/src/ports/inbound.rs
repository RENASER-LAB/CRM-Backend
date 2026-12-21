//! Puertos de entrada de Studios: lo que el módulo ofrece a su adaptador HTTP. Los comandos (pedir, cancelar, aprobar, devolver,
//! registrar material y guardar el perfil) y las consultas (ver, listar, descargar el video, materiales y perfil) van en
//! traits separados (CQRS ligero). Los handlers dependen de estos traits, nunca de los puertos de salida (ARCH-02). Los
//! implementan [`crate::use_cases::ServicioComandos`] y [`crate::use_cases::ServicioConsultas`].

use crate::ports::outbound::{
    CursorMateriales, CursorProducciones, MaterialVista, PerfilVista, ProduccionVista, ResumenProduccion,
};
use kernel::{Actor, EmpresaId, ErrorAlmacen, Limite, MarcaId, Pagina};
use std::future::Future;
use time::OffsetDateTime;
use uuid::Uuid;

/// Qué impidió una operación de Studios. El adaptador HTTP lo traduce sin exponer detalles internos.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorStudios {
    /// La persona no tiene el permiso en esa empresa (403).
    #[error("sin permiso")]
    SinPermiso,
    /// La empresa no existe o la persona no es de ella (404).
    #[error("la empresa no existe")]
    Oculto,
    /// La marca, la producción o el material no existe, o es de otra marca o empresa (404).
    #[error("no existe")]
    NoExiste,
    /// Un dato no sirve: qué campo y por qué (422).
    #[error("{campo}: {motivo}")]
    Invalido { campo: &'static str, motivo: String },
    /// La marca está archivada (409).
    #[error("la marca está archivada")]
    MarcaArchivada,
    /// Un material del pedido no tiene permiso de uso vigente (409, 041-R5).
    #[error("el material {0} no tiene permiso de uso vigente")]
    SinPermisoDeUso(Uuid),
    /// El estado o la versión no permiten la operación (409): código estable y mensaje.
    #[error("{1}")]
    Conflicto(&'static str, String),
    /// Un servicio de producción (leer el video, medirlo) no respondió (503). Sin detalles internos.
    #[error("{0}")]
    NoDisponible(&'static str),
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// El pedido tal como llega de fuera: modo y formato como texto, que el caso de uso valida.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatosPedido {
    pub marca: MarcaId,
    pub modo: String,
    pub formato: String,
    pub orden: String,
    pub duracion_ms: u32,
    pub presupuesto_tokens: Option<u64>,
    pub materiales: Vec<Uuid>,
    /// La cabecera `Idempotency-Key`: repetirla no duplica la producción.
    pub clave: String,
}

/// Un material nuevo: la ruta es relativa a la carpeta de entrada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatosMaterialNuevo {
    pub marca: MarcaId,
    pub ruta: String,
    pub con_permiso_uso: bool,
    pub permiso_vence_en: Option<OffsetDateTime>,
}

/// El perfil que se guarda, con la versión que la persona leyó (0 si la marca no tenía).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatosPerfil {
    pub publico: String,
    pub voz: String,
    pub paleta: String,
    pub tipografia: String,
    pub ofertas: String,
    pub referencias: String,
    pub version: i32,
}

/// Lo que devuelve un comando sobre una producción: su id y su estado nuevo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultadoProduccion {
    pub id: Uuid,
    pub estado: &'static str,
    /// `false` si el pedido repetía una clave y devolvió la producción que ya existía.
    pub nueva: bool,
}

/// El material registrado, o el que ya existía con esa huella.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultadoMaterial {
    pub id: Uuid,
    pub nuevo: bool,
}

/// Un video listo para descargar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoDescargable {
    pub bytes: Vec<u8>,
    /// Nombre sugerido para el archivo.
    pub nombre: String,
}

/// Los comandos de Studios.
pub trait ComandosStudios: Send + Sync {
    /// Pide una producción (`studios:pedir`). Idempotente por `clave`.
    fn pedir(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: DatosPedido,
    ) -> impl Future<Output = Result<ResultadoProduccion, ErrorStudios>> + Send;

    /// Cancela una producción (`studios:pedir`).
    fn cancelar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: Uuid,
    ) -> impl Future<Output = Result<ResultadoProduccion, ErrorStudios>> + Send;

    /// Aprueba un video en revisión (`studios:aprobar`); `version` es la que la persona vio.
    fn aprobar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: Uuid,
        version: i32,
    ) -> impl Future<Output = Result<ResultadoProduccion, ErrorStudios>> + Send;

    /// Devuelve con una nota un video en revisión (`studios:aprobar`); vuelve a la cola.
    fn devolver(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: Uuid,
        version: i32,
        nota: String,
    ) -> impl Future<Output = Result<ResultadoProduccion, ErrorStudios>> + Send;

    /// Registra un material que ya está en la carpeta de entrada (`studios:pedir`).
    fn registrar_material(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: DatosMaterialNuevo,
    ) -> impl Future<Output = Result<ResultadoMaterial, ErrorStudios>> + Send;

    /// Guarda el perfil creativo de una marca (`marcas:manejar`).
    fn guardar_perfil(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        marca: MarcaId,
        datos: DatosPerfil,
    ) -> impl Future<Output = Result<(), ErrorStudios>> + Send;
}

/// Qué filtra y desde dónde sigue una lista.
#[derive(Debug, Clone, Copy)]
pub struct FiltroProducciones<'a> {
    pub estado: Option<&'a str>,
    pub despues: Option<CursorProducciones>,
    pub limite: Limite,
}

/// Las consultas de Studios.
pub trait ConsultasStudios: Send + Sync {
    /// Una producción (`studios:ver`).
    fn ver(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: Uuid,
    ) -> impl Future<Output = Result<ProduccionVista, ErrorStudios>> + Send;

    /// Una página de producciones (`studios:ver`).
    fn listar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        filtro: FiltroProducciones<'_>,
    ) -> impl Future<Output = Result<Pagina<ResumenProduccion, CursorProducciones>, ErrorStudios>> + Send;

    /// El video montado de una producción (`studios:ver`); `NoExiste` si aún no tiene.
    fn video(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: Uuid,
    ) -> impl Future<Output = Result<VideoDescargable, ErrorStudios>> + Send;

    /// Una página de materiales (`studios:ver`).
    fn materiales(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        despues: Option<CursorMateriales>,
        limite: Limite,
    ) -> impl Future<Output = Result<Pagina<MaterialVista, CursorMateriales>, ErrorStudios>> + Send;

    /// El perfil de una marca (`studios:ver`).
    fn perfil(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        marca: MarcaId,
    ) -> impl Future<Output = Result<PerfilVista, ErrorStudios>> + Send;
}
