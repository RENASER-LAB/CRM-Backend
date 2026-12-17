//! El contrato con la red social (spec 023, R13): publicar, verificar lo incierto y medir. En esta fase lo cumple solo el
//! simulador local de `publicaciones-outbound` (P9-A): no hay cuentas, tokens ni llamadas reales a Meta ni a TikTok. Cuando el
//! dueño apruebe cuentas reales, otra spec trae sus adaptadores detrás de estos mismos puertos, sin tocar dominio ni casos de uso.
//! La credencial es asunto del adaptador: la solicitud no lleva tokens. Cada llamada tiene tiempo máximo en el adaptador.

use crate::ports::outbound::DestinoId;
use publicaciones_domain::{Plataforma, Ubicacion};
use std::future::Future;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

/// Una lámina que sale: su orden y su archivo (la URL pública que piden las redes es asunto del adaptador real).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaminaPublica {
    pub orden: u16,
    pub archivo: Uuid,
}

/// Lo que se entrega a la red. El id del destino viaja como clave de idempotencia (023-R15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SolicitudPublicacion {
    pub clave_idempotencia: DestinoId,
    pub red: Plataforma,
    pub ubicacion: Ubicacion,
    /// La cuenta en la red (el `id_externo` del canal).
    pub cuenta_externa: String,
    pub titulo: String,
    pub texto: String,
    pub laminas: Vec<LaminaPublica>,
}

/// Lo que respondió la red.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResultadoPublicacion {
    /// Salió: su id y su enlace en la red, y un aviso si lo hay.
    Publicada {
        id_externo: String,
        enlace: String,
        detalle: Option<String>,
    },
    /// La red la rechazó antes de publicar, con un motivo legible.
    Rechazada { motivo: String },
    /// No se sabe si salió.
    Incierta { motivo: String },
    /// La red pide esperar hasta `vuelve_en`.
    LimiteDeRed { vuelve_en: OffsetDateTime },
}

/// Publicar en la red.
pub trait PublicarEnRed: Send + Sync {
    /// Entrega la solicitud; repetir la misma clave devuelve lo mismo y no publica otra vez.
    fn publicar(&self, solicitud: &SolicitudPublicacion)
    -> impl Future<Output = ResultadoPublicacion> + Send;
}

/// Lo que se encontró al verificar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hallazgo {
    pub id_externo: String,
    pub enlace: String,
}

/// Verificar si algo incierto salió, como n8n: entre lo publicado hace poco en la cuenta, por el comienzo del texto.
pub trait VerificarEnRed: Send + Sync {
    /// Lo publicado en `cuenta_externa` de `red` cuyo texto empieza con `comienzo`; `None` si no aparece.
    fn buscar_reciente(
        &self,
        red: Plataforma,
        cuenta_externa: &str,
        comienzo: &str,
    ) -> impl Future<Output = Option<Hallazgo>> + Send;
}

/// Las cifras de un día (no negativas).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Metricas {
    pub alcance: u32,
    pub visualizaciones: u32,
    pub interacciones: u32,
    pub clics: u32,
}

/// Medir lo publicado.
pub trait MedirEnRed: Send + Sync {
    /// Las cifras de `id_externo` en `dia`; `None` si la red no las da.
    fn medir(
        &self,
        red: Plataforma,
        cuenta_externa: &str,
        id_externo: &str,
        dia: Date,
    ) -> impl Future<Output = Option<Metricas>> + Send;
}
