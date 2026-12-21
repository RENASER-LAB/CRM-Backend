//! El trabajador de vectores (spec 025, 025-R3): no es HTTP, lo mueve el tiempo. Llama en bucle a
//! [`CalcularVectores::paso`]: si hubo trabajo sigue en seguida; si no, descansa `intervalo`; si la base falla, espera cada
//! vez más. Es una tarea de Tokio supervisada (si entra en pánico se relanza), cancelable con la señal de apagado y acotada:
//! un paso a la vez, y ese paso nunca se corta a la mitad (ARCH-07). Es el mismo patrón que el de notificaciones.

use ia_application::{CalcularVectores, PasoEmbeddings};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tokio::task::JoinHandle;

/// Cada cuánto despierta y cuánto espera tras un error.
#[derive(Debug, Clone, Copy)]
pub struct ConfigTrabajador {
    /// Descanso cuando no hay documentos esperando.
    pub intervalo: Duration,
    /// Espera tras el primer error seguido; se duplica en cada uno.
    pub espera_tras_error: Duration,
    /// Tope de esa espera, y también de la pausa antes de relanzar el bucle si entra en pánico.
    pub espera_maxima: Duration,
}

impl Default for ConfigTrabajador {
    /// Una vuelta cada 2 s sin trabajo; errores: 5 s, 10 s, 20 s… hasta 60 s.
    fn default() -> Self {
        Self {
            intervalo: Duration::from_secs(2),
            espera_tras_error: Duration::from_secs(5),
            espera_maxima: Duration::from_secs(60),
        }
    }
}

/// Lanza el trabajador supervisado; `apps/api` espera su `JoinHandle` al apagar. Corre hasta que `apagado` valga `true`.
pub fn lanzar<P>(proceso: Arc<P>, config: ConfigTrabajador, apagado: watch::Receiver<bool>) -> JoinHandle<()>
where
    P: CalcularVectores + 'static,
{
    tokio::spawn(supervisar(proceso, config, apagado))
}

/// Corre el bucle en su propia tarea y, si muere por un pánico, lo deja en las trazas y lo relanza tras una pausa creciente.
async fn supervisar<P>(proceso: Arc<P>, config: ConfigTrabajador, mut apagado: watch::Receiver<bool>)
where
    P: CalcularVectores + 'static,
{
    let mut panicos: u32 = 0;
    while !*apagado.borrow() {
        match tokio::spawn(bucle(Arc::clone(&proceso), config, apagado.clone())).await {
            Ok(()) => return,
            Err(e) if e.is_panic() => {
                panicos = panicos.saturating_add(1);
                tracing::error!(panicos, "el trabajador de vectores entró en pánico; se relanza");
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

/// Duerme `duracion`, o menos si llega la señal de apagado. `false` si hay que parar (también si se cerró el canal).
async fn descansar(duracion: Duration, apagado: &mut watch::Receiver<bool>) -> bool {
    if *apagado.borrow() {
        return false;
    }
    tokio::select! {
        () = tokio::time::sleep(duracion) => !*apagado.borrow(),
        cambio = apagado.changed() => cambio.is_ok() && !*apagado.borrow(),
    }
}

/// Un paso tras otro hasta el apagado. Las trazas llevan el resultado, nunca textos.
async fn bucle<P: CalcularVectores>(
    proceso: Arc<P>,
    config: ConfigTrabajador,
    mut apagado: watch::Receiver<bool>,
) {
    let mut errores: u32 = 0;
    while !*apagado.borrow() {
        let espera = match proceso.paso().await {
            Ok(PasoEmbeddings::SinTrabajo) => {
                errores = 0;
                config.intervalo
            }
            Ok(paso) => {
                errores = 0;
                tracing::debug!(?paso, "paso del trabajador de vectores");
                continue;
            }
            Err(e) => {
                errores = errores.saturating_add(1);
                tracing::warn!(error = %e, errores, "el trabajador de vectores no pudo avanzar");
                pausa(config, errores)
            }
        };
        if !descansar(espera, &mut apagado).await {
            return;
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use kernel::ErrorAlmacen;
    use std::sync::Mutex;

    /// Un paso guionado: devuelve lo que le dieron, en orden, y después «sin trabajo».
    struct Guion(Mutex<Vec<Result<PasoEmbeddings, ErrorAlmacen>>>, Mutex<usize>);

    impl CalcularVectores for Guion {
        /// Cuenta cada vuelta y devuelve el siguiente resultado al bucle de prueba.
        async fn paso(&self) -> Result<PasoEmbeddings, ErrorAlmacen> {
            *self.1.lock().unwrap() += 1;
            self.0
                .lock()
                .unwrap()
                .pop()
                .unwrap_or(Ok(PasoEmbeddings::SinTrabajo))
        }
    }

    /// Reduce los intervalos de la prueba sin cambiar el cálculo de las pausas.
    fn rapido() -> ConfigTrabajador {
        ConfigTrabajador {
            intervalo: Duration::from_millis(10),
            espera_tras_error: Duration::from_millis(10),
            espera_maxima: Duration::from_millis(40),
        }
    }

    #[tokio::test]
    async fn sigue_mientras_hay_trabajo_aguanta_un_error_y_se_apaga_cuando_se_le_pide() {
        // Aceptación: 025-R3
        let guion = Arc::new(Guion(
            Mutex::new(vec![
                Ok(PasoEmbeddings::Listo),
                Err(ErrorAlmacen::NoDisponible),
                Ok(PasoEmbeddings::Avanzo),
            ]),
            Mutex::new(0),
        ));
        let (avisar, apagado) = watch::channel(false);
        let tarea = lanzar(Arc::clone(&guion), rapido(), apagado);
        tokio::time::sleep(Duration::from_millis(150)).await;
        avisar.send(true).unwrap();
        tokio::time::timeout(Duration::from_secs(2), tarea)
            .await
            .unwrap()
            .unwrap();
        assert!(guion.0.lock().unwrap().is_empty(), "usó todo el guion");
        assert!(*guion.1.lock().unwrap() >= 4);
    }

    #[test]
    fn la_pausa_crece_y_tiene_tope() {
        let c = rapido();
        assert_eq!(pausa(c, 1), Duration::from_millis(10));
        assert_eq!(pausa(c, 2), Duration::from_millis(20));
        assert_eq!(pausa(c, 30), Duration::from_millis(40));
    }
}
