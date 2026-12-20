//! El trabajador supervisado de `apps/api`: una sola tarea de Tokio, supervisada, acotada y cancelable (ARCH-07). Lo usan el
//! agente de publicaciones y el trabajo que vence ofertas de la lista de espera (spec 020); `ConfigTrabajador::nombre` dice
//! cuál es en las trazas. En cada vuelta toma hasta `por_vuelta` pedidos seguidos con la acción que le pasa `apps/api` (en
//! producción, [`publicaciones_application::use_cases::Procesador::procesar_siguiente`] o
//! [`eventos_application::TrabajoDeOfertas::pasada`]); si la cola quedó sin pedidos o llegó al tope de la
//! vuelta, descansa `intervalo`. Un error de la cola lo deja en las trazas y descansa con espera creciente. Si el bucle entra en
//! pánico, la supervisión lo registra y lo relanza tras una pausa. Al llegar el apagado corta aun el pedido en curso: su
//! arriendo vence y la cola lo retoma (un trabajo dura minutos y el apagado no puede esperarlo). Mismo patrón que el trabajador
//! de `notificaciones-inbound`; la diferencia es que aquí la acción es un parámetro y no un puerto propio.

use eventos_application::PasadaDeOfertas;
use kernel::ErrorAlmacen;
use publicaciones_application::use_cases::ResultadoProcesar;
use std::fmt::Debug;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tokio::task::JoinHandle;

/// Lo que devuelve la acción del trabajador: si la cola quedó sin trabajo, descansa hasta la vuelta siguiente.
pub trait Resultado: Debug + Send + 'static {
    /// `true` si ya no hay nada que hacer en esta vuelta.
    fn sin_trabajo(&self) -> bool;
}

impl Resultado for ResultadoProcesar {
    /// La cola de publicaciones no tenía pedidos.
    fn sin_trabajo(&self) -> bool {
        matches!(self, Self::SinTrabajo)
    }
}

impl Resultado for studios_application::use_cases::ResultadoProcesar {
    /// La cola de Studios no tenía producciones listas.
    fn sin_trabajo(&self) -> bool {
        matches!(self, Self::SinTrabajo)
    }
}

impl Resultado for PasadaDeOfertas {
    /// La pasada no hizo ninguna oferta ([`PasadaDeOfertas::sin_trabajo`]).
    fn sin_trabajo(&self) -> bool {
        Self::sin_trabajo(self)
    }
}

/// Cada cuánto despierta el trabajador, cuántos pedidos toma por vuelta y cómo se comporta cuando algo falla.
#[derive(Debug, Clone, Copy)]
pub struct ConfigTrabajador {
    /// Qué trabajador es, para las trazas («publicaciones», «ofertas»).
    pub nombre: &'static str,
    /// Descanso entre vueltas.
    pub intervalo: Duration,
    /// Pedidos seguidos que toma antes de descansar; al menos 1.
    pub por_vuelta: u16,
    /// Espera tras el primer error de la cola; se duplica en cada error seguido.
    pub espera_tras_error: Duration,
    /// Tope de esa espera, y también de la pausa antes de relanzar el bucle si entra en pánico.
    pub espera_maxima: Duration,
}

/// Cómo terminó una vuelta.
enum Vuelta {
    /// Llegó el apagado: hay que salir.
    Apagar,
    /// La cola quedó sin pedidos o se llegó al tope de la vuelta.
    Descansar,
    /// La cola no respondió.
    Fallo(ErrorAlmacen),
}

/// Lanza el trabajador supervisado y devuelve su `JoinHandle`: quien lo lanza lo espera al apagar y deja en las trazas si
/// terminó con error o pánico. Corre hasta que `apagado` valga `true` (o su emisor desaparezca).
pub fn lanzar<F, Fut, T>(
    accion: F,
    config: ConfigTrabajador,
    apagado: watch::Receiver<bool>,
) -> JoinHandle<()>
where
    F: Fn() -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<T, ErrorAlmacen>> + Send + 'static,
    T: Resultado,
{
    tokio::spawn(supervisar(Arc::new(accion), config, apagado))
}

/// La supervisión: corre el bucle en su propia tarea para ver si muere por un pánico y, en ese caso, lo relanza.
async fn supervisar<F, Fut, T>(accion: Arc<F>, config: ConfigTrabajador, mut apagado: watch::Receiver<bool>)
where
    F: Fn() -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<T, ErrorAlmacen>> + Send + 'static,
    T: Resultado,
{
    let mut panicos: u32 = 0;
    while !*apagado.borrow() {
        let bucle = tokio::spawn(bucle(Arc::clone(&accion), config, apagado.clone()));
        match bucle.await {
            Ok(()) => return,
            Err(e) if e.is_panic() => {
                panicos = panicos.saturating_add(1);
                tracing::error!(
                    trabajador = config.nombre,
                    panicos,
                    "el trabajador entró en pánico; se relanza"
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

/// Duerme `duracion`, o menos si llega el apagado. Devuelve `false` si hay que parar: ya se estaba apagando, llegó la señal o
/// se descartó el emisor del canal (nadie podrá avisar nunca más, y eso se trata como apagado: si no, `changed` devolvería
/// error al instante y el bucle giraría sin dormir).
async fn descansar(duracion: Duration, apagado: &mut watch::Receiver<bool>) -> bool {
    if *apagado.borrow() {
        return false;
    }
    tokio::select! {
        () = tokio::time::sleep(duracion) => !*apagado.borrow(),
        cambio = apagado.changed() => cambio.is_ok() && !*apagado.borrow(),
    }
}

/// Una vuelta: hasta `por_vuelta` pedidos seguidos. Se corta en cuanto la cola dice «sin trabajo», falla, o llega el apagado
/// (aun a mitad de un pedido: ese pedido queda con su arriendo y lo retoma la cola).
async fn una_vuelta<F, Fut, T>(
    accion: &F,
    config: ConfigTrabajador,
    apagado: &mut watch::Receiver<bool>,
) -> Vuelta
where
    F: Fn() -> Fut,
    Fut: Future<Output = Result<T, ErrorAlmacen>>,
    T: Resultado,
{
    for _ in 0..config.por_vuelta.max(1) {
        let resultado = tokio::select! {
            _ = apagado.changed() => return Vuelta::Apagar,
            r = accion() => r,
        };
        match resultado {
            Ok(r) if r.sin_trabajo() => return Vuelta::Descansar,
            Ok(otro) => {
                tracing::debug!(trabajador = config.nombre, resultado = ?otro, "vuelta del trabajador")
            }
            Err(e) => return Vuelta::Fallo(e),
        }
    }
    Vuelta::Descansar
}

/// El bucle: una vuelta tras otra hasta el apagado. Tras una vuelta normal descansa `intervalo`; si la cola falla, descansa
/// con espera creciente y lo deja en las trazas.
async fn bucle<F, Fut, T>(accion: Arc<F>, config: ConfigTrabajador, mut apagado: watch::Receiver<bool>)
where
    F: Fn() -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<T, ErrorAlmacen>> + Send + 'static,
    T: Resultado,
{
    let mut errores: u32 = 0;
    while !*apagado.borrow() {
        let espera = match una_vuelta(accion.as_ref(), config, &mut apagado).await {
            Vuelta::Apagar => {
                tracing::info!(
                    trabajador = config.nombre,
                    "apagado: se corta el pedido en curso; la cola lo retoma (las publicaciones al vencer su arriendo)"
                );
                return;
            }
            Vuelta::Descansar => {
                errores = 0;
                config.intervalo
            }
            Vuelta::Fallo(e) => {
                errores = errores.saturating_add(1);
                tracing::warn!(trabajador = config.nombre, error = %e, seguidos = errores, "la cola no respondió; se reintenta con espera creciente");
                pausa(config, errores)
            }
        };
        if !descansar(espera, &mut apagado).await {
            return;
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod pruebas {
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU32, Ordering};
    use tokio::time::{sleep, timeout};

    fn config(intervalo_ms: u64, por_vuelta: u16) -> ConfigTrabajador {
        ConfigTrabajador {
            nombre: "prueba",
            intervalo: Duration::from_millis(intervalo_ms),
            por_vuelta,
            espera_tras_error: Duration::from_millis(20),
            espera_maxima: Duration::from_millis(80),
        }
    }

    /// Una acción que cuenta sus llamadas y devuelve lo que diga `guion` (la última respuesta se repite).
    fn con_guion(
        guion: Vec<Result<ResultadoProcesar, ErrorAlmacen>>,
    ) -> (
        Arc<AtomicU32>,
        impl Fn() -> std::future::Ready<Result<ResultadoProcesar, ErrorAlmacen>> + Send + Sync + 'static,
    ) {
        let llamadas = Arc::new(AtomicU32::new(0));
        let guion = Arc::new(Mutex::new(guion));
        let n = Arc::clone(&llamadas);
        let accion = move || {
            let i = n.fetch_add(1, Ordering::SeqCst) as usize;
            let guion = guion.lock().unwrap();
            std::future::ready(guion[i.min(guion.len() - 1)].clone())
        };
        (llamadas, accion)
    }

    fn terminado() -> Result<ResultadoProcesar, ErrorAlmacen> {
        Ok(ResultadoProcesar::Terminado {
            publicacion: uuid::Uuid::from_u128(1),
        })
    }

    fn sin_trabajo() -> Result<ResultadoProcesar, ErrorAlmacen> {
        Ok(ResultadoProcesar::SinTrabajo)
    }

    /// Espera a que el trabajador termine tras el apagado, con tope: si no termina, la prueba falla.
    async fn apagar(avisar: &watch::Sender<bool>, tarea: JoinHandle<()>) {
        avisar.send(true).unwrap();
        timeout(Duration::from_secs(2), tarea)
            .await
            .expect("el trabajador no terminó tras el apagado")
            .unwrap();
    }

    #[tokio::test]
    async fn sigue_mientras_haya_pedidos_y_descansa_cuando_no_hay_mas() {
        let (llamadas, accion) = con_guion(vec![terminado(), terminado(), sin_trabajo()]);
        let (avisar, aviso) = watch::channel(false);
        let tarea = lanzar(accion, config(10_000, 10), aviso);
        sleep(Duration::from_millis(150)).await;
        // Tomó los dos pedidos, vio la cola vacía y se puso a descansar (el intervalo es largo): 3 llamadas, no más.
        assert_eq!(llamadas.load(Ordering::SeqCst), 3);
        apagar(&avisar, tarea).await;
    }

    #[tokio::test]
    async fn una_vuelta_toma_a_lo_mas_el_tope_de_pedidos_y_luego_descansa() {
        let (llamadas, accion) = con_guion(vec![terminado()]);
        let (avisar, aviso) = watch::channel(false);
        let tarea = lanzar(accion, config(10_000, 2), aviso);
        sleep(Duration::from_millis(150)).await;
        assert_eq!(llamadas.load(Ordering::SeqCst), 2, "el tope por vuelta es 2");
        apagar(&avisar, tarea).await;
    }

    #[tokio::test]
    async fn despues_del_intervalo_empieza_otra_vuelta() {
        let (llamadas, accion) = con_guion(vec![terminado()]);
        let (avisar, aviso) = watch::channel(false);
        let tarea = lanzar(accion, config(60, 1), aviso);
        sleep(Duration::from_millis(250)).await;
        assert!(
            llamadas.load(Ordering::SeqCst) >= 3,
            "{}",
            llamadas.load(Ordering::SeqCst)
        );
        apagar(&avisar, tarea).await;
    }

    #[tokio::test]
    async fn un_error_de_la_cola_espera_y_reintenta_sin_girar() {
        let error = Err(ErrorAlmacen::NoDisponible);
        let (llamadas, accion) = con_guion(vec![error.clone(), error, sin_trabajo()]);
        let (avisar, aviso) = watch::channel(false);
        let tarea = lanzar(accion, config(10_000, 5), aviso);
        sleep(Duration::from_millis(40)).await;
        // La primera espera es de 20 ms: a los 40 ms no pudo haber más que 2 o 3 llamadas, nunca un bucle sin dormir.
        assert!(
            llamadas.load(Ordering::SeqCst) <= 3,
            "{}",
            llamadas.load(Ordering::SeqCst)
        );
        sleep(Duration::from_millis(250)).await;
        assert_eq!(
            llamadas.load(Ordering::SeqCst),
            3,
            "se recuperó con la tercera llamada"
        );
        apagar(&avisar, tarea).await;
    }

    #[tokio::test]
    async fn un_panico_se_relanza_y_el_trabajo_sigue() {
        let llamadas = Arc::new(AtomicU32::new(0));
        let n = Arc::clone(&llamadas);
        let accion = move || {
            let i = n.fetch_add(1, Ordering::SeqCst);
            async move {
                assert!(i != 0, "pánico de prueba");
                Ok::<_, ErrorAlmacen>(ResultadoProcesar::SinTrabajo)
            }
        };
        let (avisar, aviso) = watch::channel(false);
        let tarea = lanzar(accion, config(10_000, 1), aviso);
        sleep(Duration::from_millis(300)).await;
        assert_eq!(
            llamadas.load(Ordering::SeqCst),
            2,
            "tras el pánico volvió a llamar una vez"
        );
        apagar(&avisar, tarea).await;
    }

    #[tokio::test]
    async fn el_apagado_corta_el_pedido_en_curso() {
        let empezo = Arc::new(AtomicU32::new(0));
        let n = Arc::clone(&empezo);
        let accion = move || {
            n.fetch_add(1, Ordering::SeqCst);
            async {
                sleep(Duration::from_secs(60)).await;
                Ok::<_, ErrorAlmacen>(ResultadoProcesar::SinTrabajo)
            }
        };
        let (avisar, aviso) = watch::channel(false);
        let tarea = lanzar(accion, config(10, 1), aviso);
        sleep(Duration::from_millis(50)).await;
        assert_eq!(empezo.load(Ordering::SeqCst), 1);
        apagar(&avisar, tarea).await;
    }

    #[tokio::test]
    async fn si_ya_se_estaba_apagando_no_toma_ningun_pedido() {
        let (llamadas, accion) = con_guion(vec![terminado()]);
        let (avisar, aviso) = watch::channel(true);
        let tarea = lanzar(accion, config(10, 1), aviso);
        timeout(Duration::from_secs(2), tarea).await.unwrap().unwrap();
        assert_eq!(llamadas.load(Ordering::SeqCst), 0);
        drop(avisar);
    }

    #[tokio::test]
    async fn si_desaparece_el_emisor_del_aviso_termina_en_vez_de_girar() {
        let (llamadas, accion) = con_guion(vec![sin_trabajo()]);
        let (avisar, aviso) = watch::channel(false);
        let tarea = lanzar(accion, config(10, 1), aviso);
        sleep(Duration::from_millis(30)).await;
        drop(avisar);
        timeout(Duration::from_secs(2), tarea)
            .await
            .expect("no terminó al desaparecer el emisor")
            .unwrap();
        assert!(llamadas.load(Ordering::SeqCst) < 100, "giró sin dormir");
    }

    #[test]
    fn la_pausa_crece_al_doble_y_no_pasa_del_tope() {
        let c = config(1, 1);
        let esperas: Vec<_> = (1..=5).map(|v| pausa(c, v).as_millis()).collect();
        assert_eq!(esperas, [20, 40, 80, 80, 80]);
        assert_eq!(pausa(c, u32::MAX), c.espera_maxima);
    }
}
