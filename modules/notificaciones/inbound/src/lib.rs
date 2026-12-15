//! Adaptador de entrada de notificaciones: el trabajador. No es HTTP: lo mueve el tiempo. Cada cierto rato (o en seguida
//! si el lote vino lleno) llama a [`ProcesarCola::procesar_lote`] y no decide nada más (ARCH-02). Es una tarea de Tokio
//! supervisada, cancelable con la señal de apagado y acotada: un lote a la vez (ARCH-07).

use kernel::ErrorAlmacen;
use notificaciones_application::ProcesarCola;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tokio::task::JoinHandle;

/// Cada cuánto despierta el trabajador y cómo se comporta cuando algo falla.
#[derive(Debug, Clone, Copy)]
pub struct ConfigTrabajador {
    /// Descanso entre vueltas cuando la cola quedó sin más trabajo.
    pub intervalo: Duration,
    /// Espera tras el primer error de la cola; se duplica en cada error seguido.
    pub espera_tras_error: Duration,
    /// Tope de esa espera, y también de la pausa antes de relanzar el bucle si entra en pánico.
    pub espera_maxima: Duration,
}

impl Default for ConfigTrabajador {
    /// Una vuelta cada 3 s; errores: 5 s, 10 s, 20 s… hasta 60 s.
    fn default() -> Self {
        Self {
            intervalo: Duration::from_secs(3),
            espera_tras_error: Duration::from_secs(5),
            espera_maxima: Duration::from_secs(60),
        }
    }
}

/// Lanza el trabajador supervisado y devuelve su `JoinHandle`: `apps/api` lo espera al apagar. Corre hasta que `apagado`
/// valga `true`; entonces termina el lote en curso (no corta un envío a la mitad) y sale. Si el bucle entra en pánico, la
/// supervisión lo deja en las trazas y lo relanza tras una pausa creciente, salvo que se esté apagando.
pub fn lanzar<P>(proceso: Arc<P>, config: ConfigTrabajador, apagado: watch::Receiver<bool>) -> JoinHandle<()>
where
    P: ProcesarCola + 'static,
{
    tokio::spawn(supervisar(proceso, config, apagado))
}

/// La supervisión: corre el bucle en su propia tarea para ver si muere por un pánico y, en ese caso, lo relanza.
async fn supervisar<P>(proceso: Arc<P>, config: ConfigTrabajador, mut apagado: watch::Receiver<bool>)
where
    P: ProcesarCola + 'static,
{
    let mut panicos: u32 = 0;
    while !*apagado.borrow() {
        let bucle = tokio::spawn(bucle(Arc::clone(&proceso), config, apagado.clone()));
        match bucle.await {
            Ok(()) => return,
            Err(e) if e.is_panic() => {
                panicos = panicos.saturating_add(1);
                tracing::error!(
                    panicos,
                    "el trabajador de notificaciones entró en pánico; se relanza"
                );
                if !descansar(pausa(config, panicos), &mut apagado).await {
                    return;
                }
            }
            Err(_) => return,
        }
    }
}

/// La espera creciente: la base, el doble, el cuádruple… sin pasar del tope.
fn pausa(config: ConfigTrabajador, veces: u32) -> Duration {
    let factor = 1u32.checked_shl(veces.saturating_sub(1)).unwrap_or(u32::MAX);
    config
        .espera_tras_error
        .checked_mul(factor)
        .map_or(config.espera_maxima, |d| d.min(config.espera_maxima))
}

/// Duerme `duracion`, o menos si llega la señal de apagado. Devuelve `false` si hay que parar: ya se estaba apagando, llegó
/// la señal o se descartó el emisor del canal (nadie podrá avisar nunca más, y eso se trata como apagado: si no, `changed`
/// devolvería error al instante y el bucle giraría sin dormir).
async fn descansar(duracion: Duration, apagado: &mut watch::Receiver<bool>) -> bool {
    if *apagado.borrow() {
        return false;
    }
    tokio::select! {
        () = tokio::time::sleep(duracion) => !*apagado.borrow(),
        cambio = apagado.changed() => cambio.is_ok() && !*apagado.borrow(),
    }
}

/// El bucle: una vuelta tras otra hasta el apagado. Si el lote vino lleno, sigue sin descansar; si no, descansa
/// `intervalo`; si la cola falla, descansa con espera creciente y lo deja en las trazas.
async fn bucle<P: ProcesarCola>(
    proceso: Arc<P>,
    config: ConfigTrabajador,
    mut apagado: watch::Receiver<bool>,
) {
    let mut errores: u32 = 0;
    while !*apagado.borrow() {
        let seguir = {
            let apagado = apagado.clone();
            move || !*apagado.borrow() && apagado.has_changed().is_ok()
        };
        let espera = match proceso.procesar_lote(&seguir).await {
            Ok(r) => {
                errores = 0;
                if r.tomados > 0 {
                    tracing::debug!(
                        r.tomados,
                        r.enviados,
                        r.reintentos,
                        r.fallidos,
                        r.devueltos,
                        "vuelta de notificaciones"
                    );
                }
                if r.hay_mas {
                    continue;
                }
                config.intervalo
            }
            Err(e) => {
                errores = errores.saturating_add(1);
                aviso_de_error(&e, errores);
                pausa(config, errores)
            }
        };
        if !descansar(espera, &mut apagado).await {
            return;
        }
    }
}

/// Deja en las trazas que la cola no respondió, con cuántas veces seguidas.
fn aviso_de_error(e: &ErrorAlmacen, seguidos: u32) {
    tracing::warn!(error = %e, seguidos, "la cola de notificaciones no respondió; se reintenta con espera creciente");
}
