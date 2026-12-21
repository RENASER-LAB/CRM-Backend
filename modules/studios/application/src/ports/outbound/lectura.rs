//! Puertos de lectura de Studios (CQRS ligero, arquitectura §8): devuelven vistas armadas por SQL directo, sin entidades del
//! dominio ni puertos de escritura. Filtran por las marcas que ve la persona. Los implementa `studios-outbound`.

use kernel::{EmpresaId, ErrorAlmacen, Limite, MarcaId, MarcasVisibles};
use std::future::Future;
use time::OffsetDateTime;
use uuid::Uuid;

/// Una producción completa, para verla.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProduccionVista {
    pub id: Uuid,
    pub marca: MarcaId,
    pub solicitante: Uuid,
    pub modo: String,
    pub formato: String,
    pub orden: String,
    pub duracion_ms: u32,
    pub estado: String,
    pub etapa: String,
    pub correcciones: u8,
    pub nota: Option<String>,
    pub motivo_fallo: Option<String>,
    pub skill_clave: Option<String>,
    pub skill_version: Option<String>,
    pub tiene_video: bool,
    pub materiales: Vec<Uuid>,
    pub version: i32,
    pub creado_en: OffsetDateTime,
}

/// Una fila de la lista.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumenProduccion {
    pub id: Uuid,
    pub marca: MarcaId,
    pub modo: String,
    pub formato: String,
    pub orden: String,
    pub duracion_ms: u32,
    pub estado: String,
    pub etapa: String,
    pub motivo_fallo: Option<String>,
    pub tiene_video: bool,
    pub version: i32,
    pub creado_en: OffsetDateTime,
}

/// De dónde sigue la página siguiente: la última fila vista.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorProducciones {
    pub creado_en: OffsetDateTime,
    pub id: Uuid,
}

/// Un material para listar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterialVista {
    pub id: Uuid,
    pub marca: MarcaId,
    pub ruta: String,
    pub huella: String,
    pub duracion_ms: u32,
    pub con_permiso_uso: bool,
    pub permiso_vence_en: Option<OffsetDateTime>,
    pub creado_en: OffsetDateTime,
}

/// De dónde sigue la página de materiales.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorMateriales {
    pub creado_en: OffsetDateTime,
    pub id: Uuid,
}

/// El perfil de una marca para mostrarlo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PerfilVista {
    pub marca: MarcaId,
    pub publico: String,
    pub voz: String,
    pub paleta: String,
    pub tipografia: String,
    pub ofertas: String,
    pub referencias: String,
    /// 0 si la marca aún no tiene perfil.
    pub version: i32,
}

/// Leer producciones.
pub trait LeerProducciones: Send + Sync {
    /// Una producción de una marca que la persona ve; `None` si no existe o es de otra marca o empresa.
    fn ver(
        &self,
        empresa: EmpresaId,
        id: Uuid,
        marcas: &MarcasVisibles,
    ) -> impl Future<Output = Result<Option<ProduccionVista>, ErrorAlmacen>> + Send;

    /// Una página de la más nueva a la más vieja, solo de las marcas visibles, con filtro opcional por estado.
    fn listar(
        &self,
        empresa: EmpresaId,
        marcas: &MarcasVisibles,
        estado: Option<&str>,
        despues: Option<CursorProducciones>,
        limite: Limite,
    ) -> impl Future<Output = Result<Vec<ResumenProduccion>, ErrorAlmacen>> + Send;

    /// La ruta (relativa a la carpeta de salida) del video de una producción visible, si ya tiene.
    fn ruta_video(
        &self,
        empresa: EmpresaId,
        id: Uuid,
        marcas: &MarcasVisibles,
    ) -> impl Future<Output = Result<Option<String>, ErrorAlmacen>> + Send;
}

/// Leer materiales.
pub trait LeerMateriales: Send + Sync {
    /// Una página de materiales de las marcas visibles, del más nuevo al más viejo.
    fn listar(
        &self,
        empresa: EmpresaId,
        marcas: &MarcasVisibles,
        despues: Option<CursorMateriales>,
        limite: Limite,
    ) -> impl Future<Output = Result<Vec<MaterialVista>, ErrorAlmacen>> + Send;
}

/// Leer el perfil de una marca.
pub trait LeerPerfiles: Send + Sync {
    /// El perfil (o uno vacío con versión 0) si la marca es visible; `None` si no existe o no es visible.
    fn perfil(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        marcas: &MarcasVisibles,
    ) -> impl Future<Output = Result<Option<PerfilVista>, ErrorAlmacen>> + Send;
}
