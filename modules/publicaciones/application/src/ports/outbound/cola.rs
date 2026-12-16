//! Puerto de salida de la cola de pedidos de publicación (la cola de trabajos de IA, `ia_trabajos`): encolar sin
//! duplicar, tomar el siguiente con arriendo y cerrarlo (terminar, fallar o esperar cupo). Lo implementa
//! `publicaciones-outbound` con la API pública del módulo de IA; lo usan `pedir_publicacion` y `procesar_siguiente`.

use kernel::{EmpresaId, ErrorAlmacen};
use std::future::Future;
use time::OffsetDateTime;
use uuid::Uuid;

/// Un pedido para encolar. `clave` hace idempotente el pedido (la misma clave en la misma empresa es el mismo trabajo);
/// `entrada` es JSON en texto con todo lo que el trabajador necesita, incluido quién pidió.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NuevoPedido {
    pub empresa: EmpresaId,
    /// El id de la publicación que el pedido va a producir (el trabajo lo lleva como referencia).
    pub referencia: Uuid,
    pub clave: String,
    pub entrada: String,
}

/// Un pedido tomado de la cola, con su intento (que sirve de candado al cerrarlo).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrabajoPedido {
    pub id: Uuid,
    pub empresa: EmpresaId,
    pub referencia: Uuid,
    pub entrada: String,
    pub intento: i16,
}

/// Por qué terminó mal un pedido (los motivos que guarda la cola).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotivoFallo {
    /// La cuenta de IA nunca se vinculó.
    SinSesion,
    SesionVencida,
    LimitePlan,
    ModeloNoDisponible,
    Tiempo,
    Otro,
}

/// La cola de pedidos de publicación.
pub trait ColaPedidos: Send + Sync {
    /// Encola sin duplicar (por `clave`) y devuelve el id del trabajo, nuevo o el que ya existía.
    fn encolar(&self, pedido: NuevoPedido) -> impl Future<Output = Result<Uuid, ErrorAlmacen>> + Send;

    /// Toma el siguiente trabajo listo (en cola o con la espera vencida), si hay.
    fn tomar_siguiente(&self) -> impl Future<Output = Result<Option<TrabajoPedido>, ErrorAlmacen>> + Send;

    /// Cierra el trabajo como terminado, con su resultado (JSON en texto).
    fn terminar(
        &self,
        trabajo: &TrabajoPedido,
        resultado: String,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;

    /// Cierra el trabajo como fallido, con su motivo.
    fn fallar(
        &self,
        trabajo: &TrabajoPedido,
        motivo: MotivoFallo,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;

    /// Lo deja esperando cupo hasta `hasta`, sin gastar; la cola lo devuelve sola cuando pasa la hora.
    fn esperar_cupo(
        &self,
        trabajo: &TrabajoPedido,
        hasta: OffsetDateTime,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}
