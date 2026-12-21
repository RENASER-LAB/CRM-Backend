//! Historial de la campaña. La edición observada y la versión de la ficha protegen escrituras distintas.
use crate::{ConsultasCampanas, ErrorDeCampanas, ErrorGuardar};
use kernel::{Actor, Autor, CampanaId, EmpresaId, ErrorAlmacen, UsuarioId};
use std::future::Future;
use std::sync::Arc;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Clone, Copy)]
pub struct EdicionVista {
    pub version: i32,
    pub archivo: Option<Uuid>,
}

pub struct Diseno {
    pub id: Uuid,
    pub nombre: String,
    pub origen: String,
    pub formato: String,
    pub creado_en: OffsetDateTime,
    pub en_edicion: bool,
    pub publicado: bool,
}

pub struct Historial {
    pub edicion: EdicionVista,
    pub datos: Vec<Diseno>,
}

pub enum AccionDiseno {
    Guardar(String),
    Usar(Uuid),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TipoDiseno {
    Generado,
    HtmlImportado,
    ZipImportado,
}

impl TipoDiseno {
    /// Traduce las tres variantes admitidas al par de columnas que conserva guardar.
    pub fn datos(self) -> (&'static str, &'static str) {
        match self {
            Self::Generado => ("generador", "zip"),
            Self::HtmlImportado => ("subida", "html"),
            Self::ZipImportado => ("subida", "zip"),
        }
    }
}

pub struct CambioDiseno {
    pub tipo: TipoDiseno,
    pub revisada_en: Option<OffsetDateTime>,
    pub edicion: EdicionVista,
    pub accion: AccionDiseno,
    pub huella: String,
    pub revision: Option<String>,
    pub usuario: UsuarioId,
}

pub enum OrigenDiseno {
    Generado {
        trabajo: Uuid,
        huella_generacion: String,
    },
    HtmlImportado,
    ZipImportado,
}

/// El adaptador de la aplicación conecta los dos servicios después de componer el generador.
pub struct ComandosDisenos<C, M> {
    pub campanas: Arc<C>,
    pub material: M,
}

pub trait MaterialDiseno: Send + Sync {
    /// Revalida la selección original con los permisos, precios y agenda de hoy.
    fn material(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        campana: CampanaId,
        trabajo: Uuid,
        generar: bool,
    ) -> impl Future<Output = Result<String, ErrorDeCampanas>> + Send;
}

pub trait GuardarDisenos: Send + Sync {
    /// Lee el origen archivado y, para el kit, la constancia de generación sin aceptar trabajo del cliente.
    fn origen(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        diseno: Option<Uuid>,
        edicion: Option<Uuid>,
    ) -> impl Future<Output = Result<OrigenDiseno, ErrorGuardar>> + Send;

    /// Comprueba los dos identificadores bajo candado y anota cada cambio efectivo.
    fn cambiar_diseno(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        campana: CampanaId,
        cambio: CambioDiseno,
    ) -> impl Future<Output = Result<(), ErrorGuardar>> + Send;
}

pub trait CambiarDisenos: Send + Sync {
    /// El diseño se identifica por la campaña y la edición vista, nunca por el título.
    fn cambiar_diseno(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        campana: CampanaId,
        edicion: EdicionVista,
        accion: AccionDiseno,
    ) -> impl Future<Output = Result<(), ErrorDeCampanas>> + Send;
}

pub enum FormatoDiseno {
    Html,
    Vista,
    Zip,
}

pub trait LeerDisenos: Send + Sync {
    /// Reúne la edición y la aprobación en una sola lectura para que los indicadores concuerden.
    fn historial(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        producto: Uuid,
    ) -> impl Future<Output = Result<Option<Historial>, ErrorAlmacen>> + Send;
    /// Resuelve primero la relación de la propia campaña y solo entonces consulta el archivo.
    fn descargar(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        producto: Uuid,
        diseno: Uuid,
        formato: FormatoDiseno,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, ErrorAlmacen>> + Send;
}

pub trait ConsultarDisenos: Send + Sync {
    /// La lectura requiere acceso a la campaña y su marca vigente.
    fn listar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> impl Future<Output = Result<Historial, ErrorDeCampanas>> + Send;
    /// El resultado puede ser la portada de vista previa o el ZIP de trabajo.
    fn descargar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        campana: CampanaId,
        diseno: Uuid,
        formato: FormatoDiseno,
    ) -> impl Future<Output = Result<Vec<u8>, ErrorDeCampanas>> + Send;
}

/// Usa la autorización de la ficha para aplicar los mismos permisos y alcance que la campaña.
pub struct ConsultasDisenos<Q, L> {
    pub consultas: Arc<Q>,
    pub leer: L,
}

impl<Q: ConsultasCampanas, L: LeerDisenos> ConsultarDisenos for ConsultasDisenos<Q, L> {
    /// Comprueba el producto de la ficha también en la consulta para evitar cambios de marca entre lecturas.
    async fn listar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> Result<Historial, ErrorDeCampanas> {
        let f = self.consultas.ficha(actor, empresa, campana).await?;
        self.leer
            .historial(empresa, campana, f.campana.producto)
            .await?
            .ok_or(ErrorDeCampanas::NoExiste)
    }

    /// Una referencia de otra campaña da el mismo resultado que un diseño inexistente.
    async fn descargar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        campana: CampanaId,
        diseno: Uuid,
        formato: FormatoDiseno,
    ) -> Result<Vec<u8>, ErrorDeCampanas> {
        let f = self.consultas.ficha(actor, empresa, campana).await?;
        self.leer
            .descargar(empresa, campana, f.campana.producto, diseno, formato)
            .await?
            .ok_or(ErrorDeCampanas::NoExiste)
    }
}
