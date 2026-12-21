//! Lo que se mide de un video con ffprobe y con el muxer `hash` de FFmpeg: duración, medidas, pistas y huella SHA-256.
//! Lo usan [`super::MontadorFfmpeg::medir`], el montaje (para saber si un material tiene audio) y el control de calidad.

use super::proceso::{arg, ejecutar};
use super::{ConfigMontaje, FORMATOS_PERMITIDOS};
use serde::Deserialize;
use std::path::Path;
use studios_application::ports::outbound::ErrorPaso;

/// Un video no dura más que esto (24 horas): un número mayor es un archivo roto.
const DURACION_MAXIMA_MS: f64 = 86_400_000.0;
/// Largo en hexadecimal de un SHA-256.
const LARGO_SHA256: usize = 64;

/// Lo que ffprobe dice de un video.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sonda {
    /// Duración del contenedor.
    pub duracion_ms: u32,
    /// Duración de la pista de video, si el archivo la declara.
    pub duracion_video_ms: Option<u32>,
    /// Duración de la pista de audio, si el archivo la declara.
    pub duracion_audio_ms: Option<u32>,
    pub ancho: u32,
    pub alto: u32,
    pub con_video: bool,
    pub con_audio: bool,
}

/// La respuesta JSON de ffprobe: un DTO propio, con solo lo que se lee.
#[derive(Debug, Deserialize)]
struct RespuestaSonda {
    #[serde(default)]
    streams: Vec<Flujo>,
    format: Option<Contenedor>,
}

/// Un flujo (pista) del archivo.
#[derive(Debug, Deserialize)]
struct Flujo {
    codec_type: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    duration: Option<String>,
}

/// La parte del contenedor que trae la duración, en segundos y como texto.
#[derive(Debug, Deserialize)]
struct Contenedor {
    duration: Option<String>,
}

/// Opciones de lectura segura de una entrada: solo el protocolo `file` y solo los lectores de video permitidos. Así un
/// archivo que finge ser una lista de reproducción o un guion de unión no puede leer otras rutas ni redes.
pub(crate) fn entrada_segura(ruta: &Path) -> Vec<std::ffi::OsString> {
    vec![
        arg("-protocol_whitelist"),
        arg("file"),
        arg("-format_whitelist"),
        arg(FORMATOS_PERMITIDOS),
        arg("-i"),
        ruta.as_os_str().to_owned(),
    ]
}

/// Segundos a milisegundos enteros; `None` si no es un número finito entre 0 y 24 horas. La usan este módulo y la
/// transcripción: es la única conversión de tiempos de los programas externos.
pub(crate) fn segundos_a_ms(segundos: f64) -> Option<u32> {
    let ms = (segundos * 1000.0).round();
    if !ms.is_finite() || !(0.0..=DURACION_MAXIMA_MS).contains(&ms) {
        return None;
    }
    u32::try_from(ms as u64).ok()
}

/// Lo mismo que [`segundos_a_ms`] para un texto como `"5.040000"`, el que escribe ffprobe.
fn texto_a_ms(texto: &str) -> Option<u32> {
    segundos_a_ms(texto.trim().parse().ok()?)
}

/// Mide un video con ffprobe. Un archivo que ffprobe no entiende es [`ErrorPaso::Invalido`]: repetir no lo arregla.
pub(crate) async fn sondear(config: &ConfigMontaje, video: &Path) -> Result<Sonda, ErrorPaso> {
    let mut args = vec![
        arg("-v"),
        arg("error"),
        arg("-show_entries"),
        arg("stream=codec_type,width,height,duration:format=duration"),
        arg("-of"),
        arg("json"),
    ];
    args.extend(entrada_segura(video));
    let salida = ejecutar(&config.ffprobe, &args, None, config.tiempo_medir).await?;
    let ilegible = ErrorPaso::Invalido("el video no se puede leer");
    if !salida.exito {
        return Err(ilegible);
    }
    let r: RespuestaSonda = serde_json::from_slice(&salida.stdout).map_err(|_| ilegible.clone())?;
    let duracion_ms = r
        .format
        .and_then(|f| f.duration)
        .and_then(|d| texto_a_ms(&d))
        .ok_or(ilegible)?;
    let video_flujo = r
        .streams
        .iter()
        .find(|f| f.codec_type.as_deref() == Some("video"));
    let de_pista = |tipo: &str| {
        r.streams
            .iter()
            .find(|f| f.codec_type.as_deref() == Some(tipo))
            .and_then(|f| f.duration.as_deref())
            .and_then(texto_a_ms)
    };
    Ok(Sonda {
        duracion_ms,
        duracion_video_ms: de_pista("video"),
        duracion_audio_ms: de_pista("audio"),
        ancho: video_flujo.and_then(|f| f.width).unwrap_or(0),
        alto: video_flujo.and_then(|f| f.height).unwrap_or(0),
        con_video: video_flujo.is_some(),
        con_audio: r.streams.iter().any(|f| f.codec_type.as_deref() == Some("audio")),
    })
}

/// La huella SHA-256 (hexadecimal) de los bytes del archivo, con el muxer `hash` de FFmpeg. El archivo se lee como datos
/// crudos (`-f data`): no se interpreta como video, así que dos archivos distintos nunca comparten huella (da lo mismo que
/// `sha256sum`). Se llama después de [`sondear`], que ya comprobó que es un video de un formato permitido.
pub(crate) async fn huella(config: &ConfigMontaje, video: &Path) -> Result<String, ErrorPaso> {
    let mut args = [
        "-nostdin",
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-f",
        "data",
        "-i",
    ]
    .map(arg)
    .to_vec();
    args.push(video.as_os_str().to_owned());
    args.extend(["-map", "0", "-c", "copy", "-f", "hash", "-hash", "sha256", "-"].map(arg));
    let salida = ejecutar(&config.ffmpeg, &args, None, config.tiempo_medir).await?;
    if !salida.exito {
        return Err(ErrorPaso::Invalido("el video no se puede leer"));
    }
    let texto = String::from_utf8_lossy(&salida.stdout);
    let hex = texto.trim().strip_prefix("SHA256=").unwrap_or_default();
    if hex.len() == LARGO_SHA256 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(hex.to_ascii_lowercase())
    } else {
        Err(ErrorPaso::Servicio)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Los segundos de ffprobe pasan a milisegundos; lo absurdo se rechaza.
    #[test]
    fn convierte_segundos() {
        assert_eq!(texto_a_ms("5.040000"), Some(5040));
        assert_eq!(texto_a_ms(" 0.5 "), Some(500));
        assert_eq!(texto_a_ms("-1"), None);
        assert_eq!(texto_a_ms("N/A"), None);
        assert_eq!(texto_a_ms("1e12"), None);
        assert_eq!(texto_a_ms("inf"), None);
    }

    /// La respuesta de ffprobe se lee con el DTO propio.
    #[test]
    fn lee_json_de_ffprobe() {
        let j = r#"{"streams":[{"codec_type":"video","width":1080,"height":1920},{"codec_type":"audio"}],"format":{"duration":"3.2"}}"#;
        let r: RespuestaSonda = serde_json::from_str(j).unwrap_or_else(|_| RespuestaSonda {
            streams: vec![],
            format: None,
        });
        assert_eq!(r.streams.len(), 2);
        assert_eq!(r.format.and_then(|f| f.duration).as_deref(), Some("3.2"));
    }
}
