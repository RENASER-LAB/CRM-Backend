//! Puertos de salida que escriben: el estado de las conexiones, las ejecuciones y sus llamadas, y la cola de trabajos.

use ia_api::{ErrorVincular, TrabajoId, TrabajoTomado};
use ia_domain::{ConexionId, EstadoConexion, MotivoFallo, NuevoTrabajo};
use kernel::{EmpresaId, ErrorAlmacen};
use std::future::Future;
use std::time::Duration;
use time::OffsetDateTime;
use uuid::Uuid;

/// Id de una ejecución (`ia_ejecuciones`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EjecucionId(pub Uuid);

/// Un cambio de estado de una conexión: de dónde viene (para que solo aplique si nadie la cambió antes) y a dónde va.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CambioConexion {
    pub conexion: ConexionId,
    pub antes: EstadoConexion,
    pub despues: EstadoConexion,
    pub cupo_vuelve_en: Option<OffsetDateTime>,
}

/// Cambiar el estado de una conexión.
pub trait GuardarConexion: Send + Sync {
    /// Aplica el cambio solo si la conexión sigue en `cambio.antes`, y deja la auditoría (actor «sistema») en la misma
    /// transacción. Devuelve `false` si ya estaba en otro estado (otro la cambió antes): no pisa nada.
    fn cambiar_estado(
        &self,
        empresa: EmpresaId,
        cambio: CambioConexion,
    ) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
}

/// Una ejecución que empieza.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NuevaEjecucion {
    pub conexion: ConexionId,
    pub agente: &'static str,
    pub modelo: String,
    pub iniciada_en: OffsetDateTime,
}

/// Cómo terminó una ejecución.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultadoEjecucion {
    Terminada,
    Fallida(MotivoFallo),
}

/// El cierre de una ejecución: su resultado, lo que gastó y la llamada al proveedor que la compone.
#[derive(Debug, Clone, PartialEq)]
pub struct CierreEjecucion {
    pub resultado: ResultadoEjecucion,
    pub tokens_entrada: u64,
    pub tokens_salida: u64,
    /// Vacío con la suscripción.
    pub costo_usd: Option<f64>,
    pub terminada_en: OffsetDateTime,
    /// Se anota como la herramienta de la llamada (`ia_llamadas.herramienta`).
    pub herramienta: &'static str,
}

/// Guardar ejecuciones y sus llamadas.
pub trait GuardarEjecucion: Send + Sync {
    /// Abre una ejecución en curso. Es una transacción corta: no queda abierta mientras se espera al proveedor (ARCH-06).
    fn abrir(
        &self,
        empresa: EmpresaId,
        nueva: &NuevaEjecucion,
    ) -> impl Future<Output = Result<EjecucionId, ErrorAlmacen>> + Send;

    /// Cierra la ejecución con su consumo y anota su llamada (`ia_llamadas`), en una sola transacción.
    fn cerrar(
        &self,
        empresa: EmpresaId,
        ejecucion: EjecucionId,
        cierre: &CierreEjecucion,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}

/// Encolar trabajos.
pub trait GuardarTrabajo: Send + Sync {
    /// Guarda el trabajo en cola. Es idempotente: si ya hay uno con esa clave en la empresa, devuelve el que existe, también
    /// si dos pedidos llegan a la vez (la restricción única deja pasar solo a uno).
    fn encolar(
        &self,
        empresa: EmpresaId,
        nuevo: &NuevoTrabajo,
        ahora: OffsetDateTime,
    ) -> impl Future<Output = Result<TrabajoId, ErrorAlmacen>> + Send;

    /// Llena `publicacion_id` del trabajo de publicación de esa empresa, solo si sigue vacío, en una transacción de la empresa.
    /// Idempotente: si ya tiene esa misma publicación devuelve `Ok`; con otra, `YaVinculado`; sin trabajo, `TrabajoNoExiste`; y si
    /// la publicación no existe en la empresa, la clave de la base lo rechaza (`PublicacionNoExiste`).
    fn vincular_publicacion(
        &self,
        empresa: EmpresaId,
        trabajo: TrabajoId,
        publicacion: Uuid,
        ahora: OffsetDateTime,
    ) -> impl Future<Output = Result<(), ErrorVincular>> + Send;
}

/// Lo que se registra de un trabajo tomado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResultadoCola {
    /// Terminó bien: su resultado (JSON en texto).
    Terminado(String),
    /// Terminó mal.
    Fallido(MotivoFallo),
    /// Se acabó el cupo: espera hasta esa hora.
    EsperaCupo(OffsetDateTime),
}

/// Llevar la cola por sus estados. Cada método es una transacción corta.
pub trait ColaDeTrabajos: Send + Sync {
    /// Toma el siguiente trabajo listo de cualquier empresa, si hay: en cola, esperando cupo cuya hora pasó, o en curso con
    /// el arriendo vencido (se cayó quien lo tenía). Lo deja en curso, arrendado hasta `ahora + arriendo` y con un intento
    /// más; dos tomadores a la vez nunca reciben el mismo. Antes, pasa a fallido el abandonado que ya se retomó
    /// `tope_abandonos` veces.
    fn tomar_siguiente(
        &self,
        ahora: OffsetDateTime,
        arriendo: Duration,
        tope_abandonos: i16,
    ) -> impl Future<Output = Result<Option<TrabajoTomado>, ErrorAlmacen>> + Send;

    /// Registra lo que pasó con un trabajo tomado, solo si sigue en curso y con el mismo intento. Devuelve `false` si otro lo
    /// retomó o se canceló (el resultado tardío no pisa nada).
    fn registrar(
        &self,
        trabajo: &TrabajoTomado,
        resultado: &ResultadoCola,
        ahora: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
}
