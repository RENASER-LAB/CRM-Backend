//! La cola de producciones del trabajador: tomar la siguiente con arriendo, guardar su avance y cerrarla. La implementa
//! `studios-outbound` con `FOR UPDATE SKIP LOCKED` (041-R11); la usa el procesador. Ningún método mantiene una transacción
//! abierta mientras el paso lento corre (ARCH-06).

use super::entorno::DatosAuditoria;
use kernel::ErrorAlmacen;
use std::future::Future;
use studios_domain::Produccion;
use time::OffsetDateTime;

/// Qué pasa con el arriendo al guardar el avance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arriendo {
    /// Sigue procesando: el arriendo se renueva hasta esa hora.
    Renovar(OffsetDateTime),
    /// Terminó (revisión, fallida o cancelada por quien pidió): suelta el arriendo.
    Soltar,
    /// Vuelve a la cola y no se toma hasta esa hora (la IA no tenía cupo).
    Esperar(OffsetDateTime),
}

/// La cola.
pub trait ColaProducciones: Send + Sync {
    /// Toma la siguiente producción lista: pendiente con la espera vencida, o procesando con el arriendo vencido (se
    /// retoma tras un reinicio). La deja procesando con intento +1 y arriendo hasta `arriendo_hasta`. Dos trabajadores no
    /// toman la misma (`FOR UPDATE SKIP LOCKED`).
    fn tomar_siguiente(
        &self,
        ahora: OffsetDateTime,
        arriendo_hasta: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<Produccion>, ErrorAlmacen>> + Send;

    /// Guarda el avance (etapa, pasos, correcciones, tokens, skill, estado) solo si la producción sigue procesando con el
    /// mismo intento. Devuelve `false` si ya no es suya (la cancelaron o se venció el arriendo): hay que parar.
    /// `auditoria` va en la misma transacción cuando el estado cambia (revisión o fallida).
    fn guardar_avance(
        &self,
        produccion: &Produccion,
        arriendo: Arriendo,
        auditoria: Option<&DatosAuditoria>,
    ) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
}
