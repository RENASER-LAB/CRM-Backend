//! Puerto de salida del lado de leer (CQRS ligero, sección 8 de `arquitectura.md`): ver una publicación y listarlas como
//! vistas armadas por SQL directo, sin pasar por el dominio. Lo implementa `publicaciones-outbound`; lo usan las consultas
//! de `GET /v1/publicaciones`. Nunca nombra puertos ni tipos de escritura.

use super::avisos::AvisoDePublicacion;
use super::identidad::PublicacionId;
use kernel::{EmpresaId, ErrorAlmacen, Limite, MarcaId};
use publicaciones_domain::{Estado, Proporcion};
use std::future::Future;
use time::OffsetDateTime;
use uuid::Uuid;

/// Una lámina vista: su orden, su título y el archivo de su imagen (vacío mientras la IA la genera).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaminaVista {
    pub orden: u16,
    pub titulo: Option<String>,
    pub archivo: Option<Uuid>,
}

/// Una publicación completa tal como se muestra. `formato` y `origen` van como texto porque la base admite más valores
/// (reel, leads, subida) que los que produce el agente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicacionVista {
    pub id: PublicacionId,
    pub marca: MarcaId,
    pub autor: Uuid,
    pub campana: Option<Uuid>,
    pub formato: String,
    pub origen: String,
    pub proporcion: Proporcion,
    pub titulo: String,
    pub texto: String,
    pub estado: Estado,
    pub creado_en: OffsetDateTime,
    pub laminas: Vec<LaminaVista>,
    /// En su orden, cada uno con su `#`.
    pub hashtags: Vec<String>,
    /// Lo que el agente dejó dicho para quien aprueba, en el orden en que lo dijo.
    pub avisos: Vec<AvisoDePublicacion>,
}

/// Una fila de la lista: lo justo para elegir cuál abrir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumenPublicacion {
    pub id: PublicacionId,
    pub marca: MarcaId,
    pub formato: String,
    pub titulo: String,
    pub estado: Estado,
    pub creado_en: OffsetDateTime,
    pub laminas: u16,
    /// El archivo de la primera lámina, para la miniatura.
    pub portada: Option<Uuid>,
}

/// Dónde seguir la lista: la publicación más nueva sale primero, así que la siguiente página es lo anterior a esta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorPublicaciones {
    pub creado_en: OffsetDateTime,
    pub id: PublicacionId,
}

/// Leer publicaciones como vistas. Corre con la seguridad por fila de la empresa, igual que escribir.
pub trait LeerPublicaciones: Send + Sync {
    /// La publicación con sus láminas y hashtags; `None` si no existe o es de otra empresa.
    fn ver(
        &self,
        empresa: EmpresaId,
        id: PublicacionId,
    ) -> impl Future<Output = Result<Option<PublicacionVista>, ErrorAlmacen>> + Send;

    /// Hasta `limite + 1` filas, de la más nueva a la más vieja, con filtro opcional de estado; la fila de más le dice al
    /// caso de uso que hay otra página ([`kernel::Pagina::desde_filas`]). `despues` es el cursor de la página anterior.
    fn listar(
        &self,
        empresa: EmpresaId,
        estado: Option<Estado>,
        despues: Option<CursorPublicaciones>,
        limite: Limite,
    ) -> impl Future<Output = Result<Vec<ResumenPublicacion>, ErrorAlmacen>> + Send;
}
