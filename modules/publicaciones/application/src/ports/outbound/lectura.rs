//! Puerto de salida del lado de leer (CQRS ligero, sección 8 de `arquitectura.md`): ver una publicación y listarlas como
//! vistas armadas por SQL directo, sin pasar por el dominio. Lo implementa `publicaciones-outbound`; lo usan las consultas
//! de `GET /v1/publicaciones`. Nunca nombra puertos ni tipos de escritura.

use super::avisos::AvisoDePublicacion;
use super::cola::MotivoFallo;
use super::identidad::PublicacionId;
use kernel::{EmpresaId, ErrorAlmacen, Limite, MarcaId, MarcasVisibles};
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
    /// La publicación con sus láminas y hashtags; `None` si no existe, es de otra empresa o es de una marca que `marcas` no
    /// incluye (spec 019: para quien no la ve, no existe).
    fn ver(
        &self,
        empresa: EmpresaId,
        id: PublicacionId,
        marcas: &MarcasVisibles,
    ) -> impl Future<Output = Result<Option<PublicacionVista>, ErrorAlmacen>> + Send;

    /// Hasta `limite + 1` filas, de la más nueva a la más vieja, solo de las marcas de `marcas` y con filtro opcional de
    /// estado; la fila de más le dice al caso de uso que hay otra página ([`kernel::Pagina::desde_filas`]). `despues` es el
    /// cursor de la página anterior.
    fn listar(
        &self,
        empresa: EmpresaId,
        marcas: &MarcasVisibles,
        estado: Option<Estado>,
        despues: Option<CursorPublicaciones>,
        limite: Limite,
    ) -> impl Future<Output = Result<Vec<ResumenPublicacion>, ErrorAlmacen>> + Send;
}

/// En qué punto está un pedido de publicación (el trabajo de la cola que la produce).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoDePedido {
    EnCola,
    EnCurso,
    /// Se acabó el cupo de la cuenta de IA: vuelve a intentarse solo a la hora de [`PedidoVista::vuelve_en`].
    EsperaCupo,
    /// La publicación quedó por aprobar: su id está en [`PedidoVista::publicacion`].
    Terminado,
    /// No se pudo producir: el porqué está en [`PedidoVista::motivo`].
    Fallido,
    Cancelado,
}

impl EstadoDePedido {
    /// El texto que ve quien consulta.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::EnCola => "en_cola",
            Self::EnCurso => "en_curso",
            Self::EsperaCupo => "espera_cupo",
            Self::Terminado => "terminado",
            Self::Fallido => "fallido",
            Self::Cancelado => "cancelado",
        }
    }
}

/// Cómo va un pedido de publicación: lo que se le cuenta a quien lo hizo. Nunca trae la entrada del trabajo, solo la marca
/// que salió de ella para decidir quién lo ve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PedidoVista {
    /// El id del trabajo que devolvió el pedido.
    pub trabajo: Uuid,
    /// La marca del pedido (spec 019): la persona que no la ve recibe «no existe». No sale por HTTP.
    pub marca: MarcaId,
    pub estado: EstadoDePedido,
    /// Solo esperando cupo: cuándo vuelve a intentarse.
    pub vuelve_en: Option<OffsetDateTime>,
    /// Solo terminado: la publicación que quedó por aprobar.
    pub publicacion: Option<Uuid>,
    /// Solo fallido: por qué.
    pub motivo: Option<MotivoFallo>,
    pub creado_en: OffsetDateTime,
}

/// Leer cómo va un pedido. Corre con la seguridad por fila de la empresa.
pub trait LeerPedidos: Send + Sync {
    /// El pedido de la empresa; `None` si no existe, es de otra empresa o no es un pedido de publicación.
    fn pedido(
        &self,
        empresa: EmpresaId,
        trabajo: Uuid,
    ) -> impl Future<Output = Result<Option<PedidoVista>, ErrorAlmacen>> + Send;
}
