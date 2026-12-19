//! Lo único de anuncios que otros módulos pueden usar (spec 024): leer una cuenta que anuncia y un Pixel de la biblioteca
//! (`recursos` tipo `pixel_meta`). Campañas lo usa para saber si la cuenta está conectada y qué Pixel mide su landing. Ninguna
//! operación recibe un actor: quien llama ya decidió el permiso. Solo los adaptadores internos de entrega reciben la referencia al secreto, nunca el token.

pub mod medios;
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use std::future::Future;
use uuid::Uuid;

macro_rules! id {
    ($nombre:ident, $que:literal) => {
        #[doc = concat!("Id de ", $que, ". Lo genera la base con `uuidv7()`.")]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $nombre(Uuid);

        impl $nombre {
            pub const fn desde(uuid: Uuid) -> Self {
                Self(uuid)
            }

            pub const fn valor(self) -> Uuid {
                self.0
            }
        }
    };
}

id!(CuentaAnunciosId, "una cuenta que anuncia (Meta o TikTok)");
id!(
    RecursoId,
    "un recurso de la biblioteca de una marca (Pixel, ponente, foto, texto…)"
);

/// Una cuenta que anuncia, como la ve otro módulo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CuentaLeida {
    pub id: CuentaAnunciosId,
    /// `estado = conectada`.
    pub conectada: bool,
    /// Su Pixel por defecto, si tiene.
    pub pixel: Option<RecursoId>,
}

/// Un Pixel de Meta de la biblioteca.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PixelLeido {
    pub id: RecursoId,
    /// La marca a la que pertenece; `None` = de la empresa, sin marca.
    pub marca: Option<MarcaId>,
    /// El id del Pixel en Meta (solo dígitos).
    pub id_meta: String,
    pub nombre: Option<String>,
}

/// Consultas que otros módulos le piden a anuncios. Solo leen, con la empresa fijada (la seguridad por fila no deja ver lo ajeno).
pub trait ConsultaAnuncios: Send + Sync {
    /// Identifica las cuentas con Pixel para calcular los pasos de una página de campañas en un viaje.
    fn cuentas_con_pixel(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Vec<CuentaAnunciosId>, ErrorAlmacen>> + Send;

    /// La cuenta de esa empresa; `None` si no existe o es de otra.
    fn cuenta(
        &self,
        empresa: EmpresaId,
        cuenta: CuentaAnunciosId,
    ) -> impl Future<Output = Result<Option<CuentaLeida>, ErrorAlmacen>> + Send;

    /// Resuelve el Pixel explícito o predeterminado y su marca antes de encolar, sin pedir credenciales.
    fn pixel_de_registro(
        &self,
        empresa: EmpresaId,
        cuenta: CuentaAnunciosId,
        seleccion: Option<RecursoId>,
    ) -> impl Future<Output = Result<Option<(RecursoId, Option<MarcaId>)>, ErrorAlmacen>> + Send;

    /// El recurso de esa empresa si es un Pixel (`pixel_meta`); `None` si no existe, es de otra empresa o es de otro tipo.
    fn pixel(
        &self,
        empresa: EmpresaId,
        recurso: RecursoId,
    ) -> impl Future<Output = Result<Option<PixelLeido>, ErrorAlmacen>> + Send;
}

/// Solo información con permiso vigente para mostrar en una campaña de esta marca.
pub struct Ponente {
    pub id: Uuid,
    pub nombre: String,
    pub texto: Option<String>,
    pub detalle: Option<String>,
}

pub trait LeerPonentes: Send + Sync {
    /// Los pedidos que no se devuelven no se pueden publicar.
    fn autorizados(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        ids: &[Uuid],
    ) -> impl Future<Output = Result<Vec<Ponente>, ErrorAlmacen>> + Send;
}

/// Referencias autorizadas para el kit. No devuelve una URL externa.
pub struct Foto {
    pub id: Uuid,
    pub archivo: Uuid,
    pub ponente: Option<Uuid>,
    pub nombre: String,
}

pub trait LeerFotos: Send + Sync {
    /// Fotos con archivo y permiso vigente en esta marca.
    fn fotos(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        ids: &[Uuid],
    ) -> impl Future<Output = Result<Vec<Foto>, ErrorAlmacen>> + Send;
}

/// Destino de una conversión. La referencia se resuelve en el adaptador, sin viajar en el evento.
pub struct DestinoMeta {
    pub marca: Option<MarcaId>,
    pub pixel: RecursoId,
    pub id_meta: String,
    pub secreto_ref: String,
}

/// El Pixel de la landing o, si no eligió uno, el de su cuenta conectada.
pub trait LeerDestinoMeta: Send + Sync {
    /// Solo entrega destinos de una integración Meta vigente de esta empresa.
    fn destino_meta(
        &self,
        empresa: EmpresaId,
        cuenta: CuentaAnunciosId,
        pixel: Option<RecursoId>,
    ) -> impl Future<Output = Result<Option<DestinoMeta>, ErrorAlmacen>> + Send;
}

/// Consulta interna para el procesador de Lead Ads, después de verificar el aviso.
pub trait LeerIntegracionMeta: Send + Sync {
    /// La referencia de la página dentro de la empresa, si su integración sigue activa.
    fn referencia_meta(
        &self,
        empresa: EmpresaId,
        pagina: &str,
    ) -> impl Future<Output = Result<Option<String>, ErrorAlmacen>> + Send;
}

/// Eventos que verifican la entrada en la página aprobada. El instante de aprobación se expresa en µs Unix.
pub struct PedidoPixel {
    pub marca_producto: MarcaId,
    pub empresa: EmpresaId,
    pub cuenta: CuentaAnunciosId,
    pub pixel: Option<RecursoId>,
    pub entradas: Vec<String>,
    pub aprobado_us: i64,
    pub espera: std::time::Duration,
}

/// El estado de una lectura, sin datos del proveedor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EstadoPixel {
    Actualizado,
    Omitido,
    SinIntegracion,
    Fallo,
}

/// La comprobación usa el historial incluso si otro servicio ya actualizó el Pixel.
pub trait MedirPixel: Send + Sync {
    /// Ejecuta una sola lectura y devuelve si hay una entrada posterior a la aprobación.
    fn medir(
        &self,
        pedido: PedidoPixel,
    ) -> impl Future<Output = Result<(EstadoPixel, bool), ErrorAlmacen>> + Send;
}

/// Un archivo de un trabajo terminado, después de la aprobación humana en generador.
pub struct FotoAprobada {
    pub marca: MarcaId,
    pub ponente: Uuid,
    pub archivo: Uuid,
    pub trabajo: Uuid,
}

pub trait IncorporarFoto: Send + Sync {
    /// Revalida al ponente bajo candado y devuelve el recurso ya aprobado si se repite el pedido.
    fn incorporar(
        &self,
        empresa: EmpresaId,
        autor: &kernel::Autor,
        foto: FotoAprobada,
    ) -> impl Future<Output = Result<Option<RecursoId>, ErrorAlmacen>> + Send;
}
