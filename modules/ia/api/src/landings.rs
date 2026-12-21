//! La reserva de generación de una campaña. La cola no interpreta las indicaciones ni las fuentes.
use kernel::{EmpresaId, ErrorAlmacen};
use std::future::Future;
use time::OffsetDateTime;
use uuid::Uuid;

pub struct Pedido {
    pub imagen: bool,
    pub empresa: EmpresaId,
    pub campana: Uuid,
    pub usuario: Uuid,
    pub clave: Uuid,
    pub entrada: String,
}

pub struct Trabajo {
    pub imagen: bool,
    pub id: Uuid,
    pub empresa: EmpresaId,
    pub campana: Uuid,
    pub usuario: Uuid,
    pub entrada: String,
    pub estado: String,
    pub resultado: Option<String>,
    pub intento: i16,
    pub abandonos: i16,
}

/// El avance conserva la reserva. Los demás resultados la liberan.
pub enum Cambio {
    Avance,
    Terminado,
    Fallido,
    Espera(OffsetDateTime),
}

pub trait ColaPaginas: Send + Sync {
    /// Devuelve el id original al repetirse la clave de la campaña.
    fn pedir(&self, pedido: Pedido) -> impl Future<Output = Result<Uuid, ErrorAlmacen>> + Send;
    /// Lee la ficha sin cruzar empresas ni campañas.
    fn ver(
        &self,
        empresa: EmpresaId,
        campana: Uuid,
        id: Uuid,
    ) -> impl Future<Output = Result<Option<Trabajo>, ErrorAlmacen>> + Send;
    /// Solo la persona que creó el pedido puede recuperarlo por su clave.
    fn recuperar(
        &self,
        empresa: EmpresaId,
        campana: Uuid,
        usuario: Uuid,
        clave: Uuid,
        imagen: bool,
    ) -> impl Future<Output = Result<Option<Trabajo>, ErrorAlmacen>> + Send;
    /// Deja de admitir cancelaciones al reservar la entrega.
    fn cancelar(
        &self,
        empresa: EmpresaId,
        campana: Uuid,
        id: Uuid,
    ) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
    /// Reserva una sola página y retoma reservas vencidas.
    fn tomar(&self) -> impl Future<Output = Result<Option<Trabajo>, ErrorAlmacen>> + Send;
    /// Solo el dueño del intento vigente puede avanzar.
    fn registrar(
        &self,
        trabajo: &Trabajo,
        cambio: Cambio,
        resultado: String,
    ) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
}
