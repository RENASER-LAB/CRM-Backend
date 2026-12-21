//! `medir` comparte un solo plazo: aunque lance varios programas, juntos no pasan de `tiempo_medir`, y vencido es `Tiempo`.
//! Necesita FFmpeg (si falta, falla con un mensaje claro).
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{Carpeta, exigir_ffmpeg, generar_video};
use std::time::Duration;
use studios_application::ports::outbound::{ErrorPaso, Montador};
use studios_outbound::montaje::{ConfigMontaje, MontadorFfmpeg};

#[tokio::test]
async fn medir_con_un_plazo_imposible_da_tiempo_y_con_uno_normal_mide() {
    // Aceptación: 041-R4
    exigir_ffmpeg();
    let c = Carpeta::nueva();
    let video = c.ruta("v.mp4");
    generar_video(&video, 2, 320, 240, true);
    let corto = MontadorFfmpeg::nuevo(ConfigMontaje {
        tiempo_medir: Duration::from_nanos(1),
        ..ConfigMontaje::default()
    });
    assert_eq!(corto.medir(&video).await, Err(ErrorPaso::Tiempo));
    let normal = MontadorFfmpeg::nuevo(ConfigMontaje::default());
    let (huella, duracion_ms) = normal.medir(&video).await.unwrap();
    assert_eq!(huella.len(), 64);
    assert!((1500..=2500).contains(&duracion_ms), "{duracion_ms}");
}
