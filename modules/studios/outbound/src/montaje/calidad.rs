//! Control de calidad del MP4 montado (041-R8): duración de cada pista (video y audio) contra el plan, medidas del formato, pista de audio y lectura
//! completa del archivo. Usa [`super::sonda`] para medir y FFmpeg para decodificar todo. Lo llama [`super::MontadorFfmpeg`].

use super::ConfigMontaje;
use super::proceso::{arg, ejecutar};
use super::sonda::{entrada_segura, sondear};
use std::path::Path;
use studios_application::ports::outbound::{ControlCalidad, ErrorPaso};
use studios_domain::{Formato, PlanEdicion};

/// Cuánto puede alejarse la duración de cada pista del MP4 de la del plan, en milisegundos (relleno del AAC y redondeo de cuadros).
const TOLERANCIA_MS: u64 = 300;

/// Decodifica el archivo completo y dice si hubo errores de lectura: FFmpeg lo lee hasta el final sin escribir nada.
async fn lectura_completa(config: &ConfigMontaje, video: &Path) -> Result<bool, ErrorPaso> {
    let mut args = vec![arg("-nostdin"), arg("-v"), arg("error")];
    args.extend(entrada_segura(video));
    args.extend(["-f", "null", "-"].map(arg));
    let salida = ejecutar(&config.ffmpeg, &args, None, config.tiempo_medir).await?;
    Ok(salida.exito && salida.stderr_vacio)
}

/// Mide el MP4 y lo compara con el plan y el formato. Un archivo ilegible no es un error del paso: queda como un problema
/// del control, para que el procesador corrija o falle con motivo. Solo un tiempo vencido o un programa caído son error.
pub(crate) async fn controlar_video(
    config: &ConfigMontaje,
    video: &Path,
    plan: &PlanEdicion,
    formato: Formato,
) -> Result<ControlCalidad, ErrorPaso> {
    let datos = match sondear(config, video).await {
        Ok(d) => d,
        Err(ErrorPaso::Invalido(_)) => {
            return Ok(ControlCalidad {
                duracion_ms: 0,
                ancho: 0,
                alto: 0,
                problemas: vec!["el archivo no se puede leer".to_owned()],
            });
        }
        Err(e) => return Err(e),
    };
    let (ancho, alto) = formato.medidas();
    let mut problemas = Vec::new();
    if !datos.con_video {
        problemas.push("el archivo no tiene pista de video".to_owned());
    }
    if (datos.ancho, datos.alto) != (ancho, alto) {
        problemas.push(format!(
            "mide {}x{} y el formato pide {ancho}x{alto}",
            datos.ancho, datos.alto
        ));
    }
    if !datos.con_audio {
        problemas.push("el archivo no tiene pista de audio".to_owned());
    }
    let esperada = plan.duracion_ms();
    for (pista, medida, existe) in [
        ("video", datos.duracion_video_ms, datos.con_video),
        ("audio", datos.duracion_audio_ms, datos.con_audio),
    ] {
        match medida {
            Some(ms) if u64::from(ms).abs_diff(esperada) > TOLERANCIA_MS => {
                problemas.push(format!(
                    "la pista de {pista} dura {ms} ms y el plan pide {esperada} ms"
                ));
            }
            None if existe => problemas.push(format!("no se pudo medir la pista de {pista}")),
            _ => {}
        }
    }
    if !lectura_completa(config, video).await? {
        problemas.push("el archivo tiene errores al leerlo completo".to_owned());
    }
    Ok(ControlCalidad {
        duracion_ms: datos.duracion_video_ms.unwrap_or(datos.duracion_ms),
        ancho: datos.ancho,
        alto: datos.alto,
        problemas,
    })
}
