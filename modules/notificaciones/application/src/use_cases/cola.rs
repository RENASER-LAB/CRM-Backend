//! Procesar la cola: tomar un lote, mandar cada correo y registrar el resultado. Son tres pasos con tres transacciones
//! cortas; mientras se espera al servidor de correo no hay transacción abierta (ARCH-06).

use crate::ports::inbound::{ProcesarCola, ResumenLote};
use crate::ports::outbound::{ColaDeEnvios, EnviarCorreo};
use kernel::ErrorAlmacen;
use notificaciones_domain::{Decision, PoliticaReintentos};
use std::time::Duration;

/// Cuánto tomar, cuánto arrendar y cómo reintentar.
#[derive(Debug, Clone, Copy)]
pub struct ConfigCola {
    /// Envíos por vuelta.
    pub lote: u16,
    /// Cuánto se reserva un envío tomado; tiene que ser mayor que el tiempo máximo de un envío.
    pub arriendo: Duration,
    pub politica: PoliticaReintentos,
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
