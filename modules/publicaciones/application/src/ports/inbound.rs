//! Puertos de entrada de publicaciones: lo que el módulo ofrece a su adaptador HTTP. Pedir una publicación (el lado de los
//! comandos) y ver o listar las que ya hay (el lado de las consultas, CQRS ligero). Los handlers dependen de estos traits,
//! nunca de los puertos de salida (ARCH-02). Los implementan [`crate::use_cases::PedirPublicacion`] y
//! [`crate::use_cases::ServicioConsultasPublicaciones`] y [`crate::use_cases::ServicioConsultasPedidos`].

pub mod salida;

use crate::ports::outbound::{
    CursorPublicaciones, ImagenLeida, PedidoVista, PublicacionId, PublicacionVista, ResumenPublicacion,
};
use crate::use_cases::{DatosEvento, ErrorPedido};
use kernel::{Actor, EmpresaId, ErrorAlmacen, Limite, MarcaId, Pagina};
use std::future::Future;
use uuid::Uuid;

/// El pedido tal como llega de fuera: formato y red como texto, que el caso de uso valida y convierte (el adaptador HTTP no
/// conoce los tipos del dominio).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatosPedido {
    pub marca: MarcaId,
    /// `carrusel`, `imagen` o `flyer`.
    pub formato: String,
    /// `instagram`, `facebook` o `tiktok`; sin ella, Instagram.
    pub plataforma: Option<String>,
    pub tema: String,
    pub brief: Option<String>,
    pub laminas: Option<u8>,
    pub evento: Option<DatosEvento>,
    /// Identifica el pedido: repetirlo no duplica el trabajo.
    pub id_pedido: String,
}

/// Pedir una publicación al agente.
pub trait PedirPublicaciones: Send + Sync {
    /// Valida el pedido y lo deja en la cola; devuelve el id del trabajo (el mismo si se repite el `id_pedido`).
    fn pedir_publicacion(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: DatosPedido,
    ) -> impl Future<Output = Result<Uuid, ErrorPedido>> + Send;
}

/// Qué filtra y desde dónde sigue una lista de publicaciones.
#[derive(Debug, Clone, Copy)]
pub struct FiltroPublicaciones<'a> {
    /// `por_aprobar`, `aprobada`…; sin él, todas.
    pub estado: Option<&'a str>,
    /// El cursor de la página anterior.
    pub despues: Option<CursorPublicaciones>,
    pub limite: Limite,
}

/// Por qué no se pudo ver o listar.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorConsultas {
    /// La persona no puede ver publicaciones en esa empresa (su rol no lo permite).
    #[error("sin permiso para ver publicaciones")]
    SinPermiso,
    /// La empresa no existe o la persona no es de ella: se oculta.
    #[error("la empresa no existe")]
    Oculto,
    /// La publicación no existe en la empresa (la de otra empresa tampoco se ve).
    #[error("la publicación no existe")]
    NoExiste,
    /// El pedido no existe en la empresa (el de otra empresa tampoco se ve).
    #[error("el pedido no existe")]
    PedidoNoExiste,
    /// La publicación, la lámina o su imagen no existen, o son de una marca que la persona no ve.
    #[error("la imagen no existe")]
    ImagenNoExiste,
    /// Un parámetro de la consulta no sirve.
    #[error("{campo}: {motivo}")]
    Invalido { campo: &'static str, motivo: String },
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Ver y listar publicaciones.
pub trait ConsultasPublicaciones: Send + Sync {
    /// Una publicación con sus láminas, hashtags y avisos.
    fn ver(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: PublicacionId,
    ) -> impl Future<Output = Result<PublicacionVista, ErrorConsultas>> + Send;

    /// Una página, de la más nueva a la más vieja, con el cursor de la siguiente.
    fn listar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        filtro: FiltroPublicaciones<'_>,
    ) -> impl Future<Output = Result<Pagina<ResumenPublicacion, CursorPublicaciones>, ErrorConsultas>> + Send;
}

/// Ver la imagen de una lámina.
pub trait ConsultaImagen: Send + Sync {
    /// Los bytes y el tipo de la imagen de esa lámina (`publicaciones:ver`).
    fn imagen(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        publicacion: PublicacionId,
        orden: u16,
    ) -> impl Future<Output = Result<ImagenLeida, ErrorConsultas>> + Send;
}

/// Ver cómo va un pedido de publicación.
pub trait ConsultasPedidos: Send + Sync {
    /// El estado del pedido (el id de trabajo que devolvió `pedir_publicacion`) con lo que le toca según su estado.
    fn ver_pedido(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        trabajo: Uuid,
    ) -> impl Future<Output = Result<PedidoVista, ErrorConsultas>> + Send;
}
