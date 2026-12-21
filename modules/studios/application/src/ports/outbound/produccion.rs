//! Los pasos lentos de una producción: transcribir, planear, montar y controlar. Los implementa `studios-outbound` (Whisper,
//! la IA del CRM y FFmpeg) y los llama el procesador, siempre sin una transacción abierta (ARCH-06).

use kernel::{EmpresaId, MarcaId};
use std::future::Future;
use std::path::{Path, PathBuf};
use studios_domain::{Corte, Formato, Modo, Palabra, PlanEdicion};
use uuid::Uuid;

/// Por qué falló un paso. Ninguna variante lleva el texto crudo de un programa o proveedor.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorPaso {
    /// La IA no tiene cupo o su sesión venció: se espera, no se gasta en otra conexión.
    #[error("la conexión de IA no está disponible")]
    SinIa,
    #[error("el paso superó su tiempo máximo")]
    Tiempo,
    /// Lo que entró no sirve (video ilegible, respuesta con otro formato): repetir igual no lo arregla.
    #[error("{0}")]
    Invalido(&'static str),
    /// Un programa, el disco o un servicio falló: se puede reintentar.
    #[error("falló un servicio de producción")]
    Servicio,
}

/// Un material en el disco, ya comprobado, para transcribirlo o montarlo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterialParaMontar {
    pub id: Uuid,
    pub ruta: PathBuf,
    pub duracion_ms: u32,
    /// Vacía si no tiene voz.
    pub palabras: Vec<Palabra>,
}

/// Qué skill escribió el plan y en qué versión (041-R13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillUsada {
    pub clave: String,
    pub version: String,
}

/// Lo que recibe el agente. Todo es dato, nunca instrucción: las instrucciones salen de la skill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encargo {
    pub empresa: EmpresaId,
    pub marca: MarcaId,
    pub modo: Modo,
    pub formato: Formato,
    pub duracion_ms: u32,
    pub orden: String,
    /// El perfil creativo de la marca, en texto; vacío si no tiene.
    pub perfil: String,
    pub materiales: Vec<MaterialParaMontar>,
    /// Lo que hay que corregir: la nota de quien devolvió o el motivo por el que el plan anterior no sirvió.
    pub correccion: Option<String>,
}

/// Lo que propone el agente, sin comprobar: el caso de uso lo pasa por [`PlanEdicion::comprobar`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropuestaPlan {
    pub titulo: String,
    pub cortes: Vec<Corte>,
    pub con_subtitulos: bool,
    pub skill: SkillUsada,
    pub tokens: u64,
}

/// El MP4 que salió del montaje.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoMontado {
    pub ruta: PathBuf,
}

/// Lo medido en el MP4. `problemas` vacío quiere decir que pasó.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlCalidad {
    pub duracion_ms: u32,
    pub ancho: u32,
    pub alto: u32,
    pub problemas: Vec<String>,
}

/// Saca las palabras de un video con sus tiempos.
pub trait Transcriptor: Send + Sync {
    fn transcribir(&self, video: &Path) -> impl Future<Output = Result<Vec<Palabra>, ErrorPaso>> + Send;
}

/// El agente que propone el plan con la skill del modo.
pub trait Planificador: Send + Sync {
    fn planear(&self, encargo: &Encargo) -> impl Future<Output = Result<PropuestaPlan, ErrorPaso>> + Send;
}

/// Mide, monta y controla videos.
pub trait Montador: Send + Sync {
    /// Huella SHA-256 (hexadecimal) y duración de un video, para registrarlo.
    fn medir(&self, video: &Path) -> impl Future<Output = Result<(String, u32), ErrorPaso>> + Send;

    /// Monta el plan en `destino` (un archivo `.mp4` que todavía no existe).
    fn montar(
        &self,
        plan: &PlanEdicion,
        formato: Formato,
        materiales: &[MaterialParaMontar],
        destino: &Path,
    ) -> impl Future<Output = Result<VideoMontado, ErrorPaso>> + Send;

    /// Comprueba el MP4 contra el plan y el formato (041-R8).
    fn controlar(
        &self,
        video: &VideoMontado,
        plan: &PlanEdicion,
        formato: Formato,
    ) -> impl Future<Output = Result<ControlCalidad, ErrorPaso>> + Send;
}
