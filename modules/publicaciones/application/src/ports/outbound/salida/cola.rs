//! La cola de salidas del trabajador (spec 023, R11 y R12): reclamar un destino vencido con arriendo (`FOR UPDATE SKIP LOCKED`, con
//! `app.trabajador` solo sobre los destinos), leer la pieza con la empresa fijada, registrar cada resultado con su intento y su
//! auditoría en una transacción corta, y listar lo que toca verificar o medir. Ninguna operación espera a la red con una
//! transacción abierta (ARCH-06). Lo implementa `publicaciones-outbound`; lo usa `use_cases::salida::Publicador`.

use super::red::Metricas;
use crate::ports::outbound::{DestinoId, PublicacionId};
use kernel::{CanalId, EmpresaId, ErrorAlmacen, EventoAuditoria};
use publicaciones_domain::{Estado, EstadoDestino, Ubicacion};
use serde_json::Value;
use std::future::Future;
use std::time::Duration;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

/// Un destino que tomó el trabajador (o que toca verificar).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DestinoReclamado {
    pub empresa: EmpresaId,
    pub destino: DestinoId,
    pub publicacion: PublicacionId,
    pub canal: CanalId,
    pub ubicacion: Ubicacion,
    /// Intentos hechos, contando el que empieza al reclamar.
    pub intentos: u16,
    /// La versión de la fila al leerla: quien registra con una anterior ya no es dueño del destino.
    pub version: i64,
}

/// Lo que sale a la red, leído con la empresa fijada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PiezaParaPublicar {
    pub estado: Estado,
    pub titulo: String,
    pub texto: String,
    /// Los archivos de las láminas en orden (vacío si alguna no tiene).
    pub laminas: Vec<Option<Uuid>>,
}

/// La fila de `destino_intentos`: modo, qué se pidió y qué respondió la red. Nunca lleva tokens ni el texto completo: la
/// solicitud lleva ids, red y largos (023-R21).
#[derive(Debug, Clone, PartialEq)]
pub struct IntentoNuevo {
    pub modo: &'static str,
    pub solicitud: Value,
    pub respuesta: Value,
}

/// Un cambio de estado del destino que registra el trabajador (o una verificación), solo si seguía en `desde`.
#[derive(Debug, Clone)]
pub struct Registro {
    pub empresa: EmpresaId,
    pub destino: DestinoId,
    /// La de [`DestinoReclamado`]: una respuesta atrasada no pisa lo que hizo otra toma.
    pub version: i64,
    pub desde: EstadoDestino,
    pub hacia: EstadoDestino,
    pub ahora: OffsetDateTime,
    pub id_externo: Option<String>,
    pub enlace: Option<String>,
    /// Un aviso legible (por ejemplo, «enviado a la bandeja de TikTok»).
    pub detalle: Option<String>,
    /// El error legible de una salida fallida, sin secretos ni la respuesta cruda.
    pub error: Option<String>,
    pub siguiente_intento_en: Option<OffsetDateTime>,
    /// El intento no cuenta (la red pidió esperar): se descuenta el que sumó el reclamo.
    pub descontar_intento: bool,
    pub intento: Option<IntentoNuevo>,
    pub auditoria: EventoAuditoria,
}

/// Un destino publicado que toca medir hoy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DestinoPorMedir {
    pub empresa: EmpresaId,
    pub destino: DestinoId,
    pub canal: CanalId,
    pub id_externo: String,
}

/// La cola de salidas.
pub trait ColaSalidas: Send + Sync {
    /// Los destinos `publicando` cuyo arriendo venció antes de `ahora` (el servicio cayó a mitad), hasta `limite`.
    fn arriendos_vencidos(
        &self,
        ahora: OffsetDateTime,
        limite: u16,
    ) -> impl Future<Output = Result<Vec<DestinoReclamado>, ErrorAlmacen>> + Send;

    /// Toma UN destino listo (programado y vencido, o en reintento con su hora vencida, de una publicación aprobada) para
    /// publicarlo: lo deja `publicando`, suma un intento y lo arrienda hasta `ahora + arriendo`. `None` si no hay.
    fn reclamar(
        &self,
        ahora: OffsetDateTime,
        arriendo: Duration,
    ) -> impl Future<Output = Result<Option<DestinoReclamado>, ErrorAlmacen>> + Send;

    /// La pieza de la publicación, leída con la empresa fijada; `None` si ya no existe.
    fn pieza(
        &self,
        empresa: EmpresaId,
        publicacion: PublicacionId,
    ) -> impl Future<Output = Result<Option<PiezaParaPublicar>, ErrorAlmacen>> + Send;

    /// Registra el cambio con su intento y su auditoría en una transacción; `false` si el destino ya no
    /// estaba en `desde` o si otro lo cambió después de leerlo.
    fn registrar(&self, r: Registro) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;

    /// Los `sin_confirmar` sin cambios desde antes de `hasta` (la espera para verificar), hasta `limite`.
    fn por_verificar(
        &self,
        hasta: OffsetDateTime,
        limite: u16,
    ) -> impl Future<Output = Result<Vec<DestinoReclamado>, ErrorAlmacen>> + Send;

    /// Los publicados desde `desde` que todavía no tienen la medición de `dia`, hasta `limite`.
    fn por_medir(
        &self,
        dia: Date,
        desde: OffsetDateTime,
        limite: u16,
    ) -> impl Future<Output = Result<Vec<DestinoPorMedir>, ErrorAlmacen>> + Send;

    /// Guarda las cifras de `dia`; medir dos veces el mismo día reemplaza la fila (023-R19).
    fn guardar_metricas(
        &self,
        d: &DestinoPorMedir,
        dia: Date,
        metricas: Metricas,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}
