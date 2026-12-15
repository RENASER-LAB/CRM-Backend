//! Procesar la cola: tomar un lote, mandar cada correo y registrar el resultado. Son tres pasos con tres transacciones
//! cortas; mientras se espera al servidor de correo no hay transacción abierta (ARCH-06).

use crate::ports::inbound::{ProcesarCola, ResumenLote};
use crate::ports::outbound::{ColaDeEnvios, EnviarCorreo};
use kernel::ErrorAlmacen;
use notificaciones_domain::{Decision, PoliticaReintentos};
use std::time::Duration;

/// Colchón del arriendo, para TODO el lote (no por cada envío): cubre tomar el lote, registrar los resultados en la base y
/// la diferencia entre relojes. Con la base muy degradada (esperas largas por una conexión) podría no alcanzar: ver la
/// spec 010. Se suma al tiempo máximo del lote al validar [`ConfigCola`].
pub const MARGEN_DEL_ARRIENDO: Duration = Duration::from_secs(30);

/// Por qué una [`ConfigCola`] no sirve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ErrorConfigCola {
    #[error("el lote tiene que ser de al menos 1 envío")]
    LoteVacio,
    #[error(
        "el arriendo ({arriendo_s} s) no cubre el lote: hacen falta al menos {necesario_s} s (lote × tiempo máximo por envío \
         + margen); si no, otro trabajador podría retomar un envío que este aún no manda y saldría dos veces"
    )]
    ArriendoCorto { arriendo_s: u64, necesario_s: u64 },
}

/// Cuánto tomar, cuánto arrendar y cómo reintentar. Solo existe si el arriendo cubre el lote entero.
#[derive(Debug, Clone, Copy)]
pub struct ConfigCola {
    lote: u16,
    arriendo: Duration,
    politica: PoliticaReintentos,
}

impl ConfigCola {
    /// Valida que el lote entero quepa en el arriendo: los envíos de un lote se mandan uno tras otro y todos quedan
    /// arrendados desde que se toman, así que el último termina, en el peor caso, `lote × tiempo_por_envio` después.
    /// Exige `arriendo ≥ lote × tiempo_por_envio + `[`MARGEN_DEL_ARRIENDO`]. `tiempo_por_envio` es el tiempo máximo de un
    /// envío completo que garantiza el adaptador de correo (30 s en `ConfigSmtp`).
    pub fn nueva(
        lote: u16,
        arriendo: Duration,
        tiempo_por_envio: Duration,
        politica: PoliticaReintentos,
    ) -> Result<Self, ErrorConfigCola> {
        if lote == 0 {
            return Err(ErrorConfigCola::LoteVacio);
        }
        let necesario = tiempo_por_envio
            .saturating_mul(u32::from(lote))
            .saturating_add(MARGEN_DEL_ARRIENDO);
        if arriendo < necesario {
            return Err(ErrorConfigCola::ArriendoCorto {
                arriendo_s: arriendo.as_secs(),
                necesario_s: necesario.as_secs(),
            });
        }
        Ok(Self {
            lote,
            arriendo,
            politica,
        })
    }

    /// Envíos por vuelta.
    pub const fn lote(&self) -> u16 {
        self.lote
    }

    /// Cuánto se reserva un lote tomado.
    pub const fn arriendo(&self) -> Duration {
        self.arriendo
    }

    /// Cuántas veces se intenta y cuánto se espera entre intentos.
    pub const fn politica(&self) -> &PoliticaReintentos {
        &self.politica
    }
}

/// Procesa la cola con una cola de envíos y un servidor de correo, ambos genéricos (DIP).
pub struct ServicioCola<C, E> {
    cola: C,
    correo: E,
    config: ConfigCola,
}

impl<C: ColaDeEnvios, E: EnviarCorreo> ServicioCola<C, E> {
    pub fn nuevo(cola: C, correo: E, config: ConfigCola) -> Self {
        Self { cola, correo, config }
    }
}

impl<C: ColaDeEnvios, E: EnviarCorreo> ProcesarCola for ServicioCola<C, E> {
    /// Toma un lote con [`ColaDeEnvios::tomar_lote`]; por cada envío manda el correo con [`EnviarCorreo::enviar`], deja
    /// que el dominio decida ([`notificaciones_domain::Envio::decidir`]) y lo registra con [`ColaDeEnvios::registrar`].
    /// Si `seguir` dice que no, devuelve lo que queda con [`ColaDeEnvios::soltar`]. Las trazas llevan el id del envío y el
    /// motivo corto, nunca el correo del destinatario.
    async fn procesar_lote(&self, seguir: &(dyn Fn() -> bool + Sync)) -> Result<ResumenLote, ErrorAlmacen> {
        let lote = self
            .cola
            .tomar_lote(self.config.lote, self.config.arriendo, &self.config.politica)
            .await?;
        let mut resumen = ResumenLote {
            tomados: lote.len(),
            hay_mas: lote.len() >= usize::from(self.config.lote),
            ..ResumenLote::default()
        };
        for envio in &lote {
            if !seguir() {
                if !self.cola.soltar(envio).await? {
                    tracing::warn!(envio = %envio.id().valor(), "otro trabajador ya retomó un envío que se iba a devolver");
                }
                resumen.devueltos += 1;
                continue;
            }
            let resultado = self.correo.enviar(envio).await;
            let decision = envio.decidir(resultado, &self.config.politica);
            match &decision {
                Decision::Enviado => {
                    resumen.enviados += 1;
                    tracing::info!(envio = %envio.id().valor(), intento = envio.intentos(), "correo enviado");
                }
                Decision::Reintentar { espera, motivo } => {
                    resumen.reintentos += 1;
                    tracing::warn!(envio = %envio.id().valor(), intento = envio.intentos(), espera_s = espera.as_secs(), motivo = motivo.como_texto(), "correo no enviado; se reintenta");
                }
                Decision::Fallido { motivo } => {
                    resumen.fallidos += 1;
                    tracing::error!(envio = %envio.id().valor(), intento = envio.intentos(), motivo = motivo.como_texto(), "correo fallido: no se intenta más");
                }
            }
            if !self.cola.registrar(envio, &decision).await? {
                tracing::warn!(envio = %envio.id().valor(), "otro trabajador retomó el envío: se descarta este resultado");
            }
        }
        Ok(resumen)
    }
}
