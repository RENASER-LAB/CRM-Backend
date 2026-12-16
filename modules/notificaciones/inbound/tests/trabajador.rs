//! El trabajador con un proceso de mentira: sigue mientras haya más, descansa cuando no, se recupera de errores y de
//! pánicos y se apaga sin cortar el lote en curso (spec 010: 010-R3 y 010-R7).
#![allow(clippy::unwrap_used, clippy::panic)]

use kernel::ErrorAlmacen;
use notificaciones_application::{ProcesarCola, ResumenLote};
use notificaciones_inbound::{ConfigTrabajador, lanzar};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{Notify, watch};

/// Lo que hace el proceso de mentira en cada vuelta.
enum Paso {
    /// Responde `Ok` con este resumen.
    Resumen(ResumenLote),
    /// La cola no responde.
    Error,
    /// Entra en pánico.
    Panico,
    /// Se queda esperando a que la prueba lo libere y anota si le dijeron que siguiera.
    Espera,
}

/// Un proceso que sigue un guion y, cuando se acaba, no encuentra trabajo.
struct Guion {
    pasos: Mutex<VecDeque<Paso>>,
    vueltas: AtomicUsize,
    liberar: Notify,
    empezo: Notify,
    dijo_seguir: Mutex<Vec<bool>>,
}

impl Guion {
    fn nuevo(pasos: impl IntoIterator<Item = Paso>) -> Arc<Self> {
        Arc::new(Self {
            pasos: Mutex::new(pasos.into_iter().collect()),
            vueltas: AtomicUsize::new(0),
            liberar: Notify::new(),
            empezo: Notify::new(),
            dijo_seguir: Mutex::new(Vec::new()),
        })
    }

    fn vueltas(&self) -> usize {
        self.vueltas.load(Ordering::SeqCst)
    }
}

fn con_mas() -> Paso {
    Paso::Resumen(ResumenLote {
        tomados: 5,
        enviados: 5,
        hay_mas: true,
        ..ResumenLote::default()
    })
}

impl ProcesarCola for Guion {
    async fn procesar_lote(&self, seguir: &(dyn Fn() -> bool + Sync)) -> Result<ResumenLote, ErrorAlmacen> {
        self.vueltas.fetch_add(1, Ordering::SeqCst);
        let paso = self.pasos.lock().unwrap().pop_front();
        match paso {
            Some(Paso::Resumen(r)) => Ok(r),
            Some(Paso::Error) => Err(ErrorAlmacen::NoDisponible),
            Some(Paso::Panico) => panic!("pánico de prueba"),
            Some(Paso::Espera) => {
                self.empezo.notify_one();
                self.liberar.notified().await;
                self.dijo_seguir.lock().unwrap().push(seguir());
                Ok(ResumenLote::default())
            }
            None => Ok(ResumenLote::default()),
        }
    }
}

fn config(intervalo_ms: u64) -> ConfigTrabajador {
    ConfigTrabajador {
        intervalo: Duration::from_millis(intervalo_ms),
        espera_tras_error: Duration::from_millis(20),
        espera_maxima: Duration::from_millis(100),
    }
}

/// Espera (hasta 3 s) a que se cumpla la condición.
async fn hasta(condicion: impl Fn() -> bool) {
    for _ in 0..300 {
        if condicion() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("no se cumplió a tiempo");
}

#[tokio::test]
async fn si_el_lote_vino_lleno_sigue_sin_descansar_y_si_no_descansa_el_intervalo() {
    let g = Guion::nuevo([con_mas(), con_mas(), con_mas()]);
    let (parar, apagado) = watch::channel(false);
    let t = lanzar(Arc::clone(&g), config(10_000), apagado);
    // Con un intervalo de 10 s, las tres primeras vueltas llegan de corrido; la cuarta ya no tiene más y descansa.
    hasta(|| g.vueltas() == 4).await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(g.vueltas(), 4, "descansa el intervalo cuando no hay más");
    parar.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(2), t)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn sin_trabajo_vuelve_a_mirar_cada_intervalo() {
    let g = Guion::nuevo([]);
    let (parar, apagado) = watch::channel(false);
    let t = lanzar(Arc::clone(&g), config(20), apagado);
    hasta(|| g.vueltas() >= 4).await;
    parar.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(2), t)
        .await
        .unwrap()
        .unwrap();
}

// Aceptación: 010-R7
#[tokio::test]
async fn al_apagarse_mientras_descansa_sale_en_seguida() {
    let g = Guion::nuevo([]);
    let (parar, apagado) = watch::channel(false);
    let t = lanzar(Arc::clone(&g), config(60_000), apagado);
    hasta(|| g.vueltas() == 1).await;
    parar.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(2), t)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(g.vueltas(), 1);
}

// Aceptación: 010-R3, 010-R7
#[tokio::test]
async fn al_apagarse_en_pleno_lote_lo_termina_y_le_dice_que_no_siga() {
    let g = Guion::nuevo([Paso::Espera]);
    let (parar, apagado) = watch::channel(false);
    let t = lanzar(Arc::clone(&g), config(10), apagado);
    g.empezo.notified().await;
    parar.send(true).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!t.is_finished(), "no corta el lote en curso");
    g.liberar.notify_one();
    tokio::time::timeout(Duration::from_secs(2), t)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        *g.dijo_seguir.lock().unwrap(),
        vec![false],
        "dentro del lote, `seguir` ya decía que no"
    );
    assert_eq!(g.vueltas(), 1, "no empieza otra vuelta");
}

#[tokio::test]
async fn un_error_de_la_cola_no_lo_mata_y_reintenta() {
    let g = Guion::nuevo([Paso::Error, Paso::Error, con_mas()]);
    let (parar, apagado) = watch::channel(false);
    let t = lanzar(Arc::clone(&g), config(10), apagado);
    hasta(|| g.vueltas() >= 4).await;
    parar.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(2), t)
        .await
        .unwrap()
        .unwrap();
}

// Aceptación: 010-R3
#[tokio::test]
async fn un_panico_se_supervisa_y_el_trabajador_se_relanza() {
    let g = Guion::nuevo([Paso::Panico, Paso::Panico, con_mas()]);
    let (parar, apagado) = watch::channel(false);
    let t = lanzar(Arc::clone(&g), config(10), apagado);
    hasta(|| g.vueltas() >= 4).await;
    assert!(!t.is_finished(), "la supervisión sigue viva");
    parar.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(2), t)
        .await
        .unwrap()
        .unwrap();
}

// Aceptación: 010-R7
#[tokio::test]
async fn si_ya_se_estaba_apagando_no_hace_ninguna_vuelta() {
    let g = Guion::nuevo([con_mas()]);
    let (_parar, apagado) = watch::channel(true);
    let t = lanzar(Arc::clone(&g), config(10), apagado);
    tokio::time::timeout(Duration::from_secs(2), t)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(g.vueltas(), 0);
}

#[tokio::test]
async fn si_se_descarta_el_emisor_del_apagado_se_trata_como_apagado_y_no_gira_sin_dormir() {
    // Descansando: sin emisor, nadie podrá avisar nunca; el trabajador sale en vez de girar.
    let g = Guion::nuevo([]);
    let (parar, apagado) = watch::channel(false);
    let t = lanzar(Arc::clone(&g), config(60_000), apagado);
    hasta(|| g.vueltas() == 1).await;
    drop(parar);
    tokio::time::timeout(Duration::from_secs(2), t)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(g.vueltas(), 1, "no hizo vueltas de más");

    // Con el emisor ya descartado desde antes, tampoco gira: a lo sumo una vuelta y sale al primer descanso.
    let g = Guion::nuevo([]);
    let (parar, apagado) = watch::channel(false);
    drop(parar);
    let t = lanzar(Arc::clone(&g), config(10), apagado);
    tokio::time::timeout(Duration::from_secs(2), t)
        .await
        .unwrap()
        .unwrap();
    assert!(g.vueltas() <= 1, "dio {} vueltas", g.vueltas());
}
