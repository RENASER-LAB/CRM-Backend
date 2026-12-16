//! Puertos de salida de las personas y los avisos del arnés. `ResolverActor` arma otra vez el `Actor` de quien pidió una
//! publicación, para que el trabajador compruebe de nuevo que todavía puede (plan §7: la IA actúa en nombre de quien
//! pidió, nunca con más permiso que él). `AvisarCoordinacion` avisa a Coordinación cuando un trabajo se detiene por falta
//! de cupo o de sesión. `AuditarPedido` deja la fila de auditoría del pedido, con actor «equipo». Los implementa
//! `publicaciones-outbound`; los usan `pedir_publicacion` y `procesar_siguiente`.

use super::auditoria::DatosAuditoria;
use kernel::{Actor, EmpresaId, ErrorAlmacen};
use std::future::Future;
use time::OffsetDateTime;
use uuid::Uuid;

/// Reconstruir el `Actor` de una persona con sus membresías actuales.
pub trait ResolverActor: Send + Sync {
    /// El actor de ese usuario con sus membresías de hoy (roles y si están activas); `None` si la persona ya no existe.
    fn actor_de(&self, usuario: Uuid) -> impl Future<Output = Result<Option<Actor>, ErrorAlmacen>> + Send;
}

/// Por qué se avisa a Coordinación.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotivoAviso {
    /// Se acabó el cupo de la cuenta de IA; el trabajo espera (a `vuelve_en`, si se sabe).
    SinCupo { vuelve_en: Option<OffsetDateTime> },
    /// La sesión de la cuenta venció: una persona tiene que reconectarla.
    SesionVencida,
}

/// Avisar a Coordinación de marketing de una empresa.
pub trait AvisarCoordinacion: Send + Sync {
    /// Avisa sin esperar: un fallo al avisar no cambia el resultado del trabajo.
    fn avisar(
        &self,
        empresa: EmpresaId,
        motivo: MotivoAviso,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}

/// Dejar la auditoría de un pedido de publicación.
pub trait AuditarPedido: Send + Sync {
    /// Anota el pedido sobre el trabajo `trabajo` (el id estable que da la cola, igual en cada reintento). `datos` trae el
    /// actor «equipo» y la persona; el adaptador agrega la entidad y lo que cambió.
    fn pedido_registrado(
        &self,
        empresa: EmpresaId,
        trabajo: Uuid,
        datos: &DatosAuditoria,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}
