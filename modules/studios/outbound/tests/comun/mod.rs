//! Ayudas de las pruebas de T2: carpetas temporales y comprobación de FFmpeg (sin FFmpeg las pruebas fallan, no se saltan).
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;
use uuid::Uuid;

/// Una carpeta temporal que se borra al terminar la prueba.
pub struct Carpeta(pub PathBuf);

impl Carpeta {
    /// Crea una carpeta nueva bajo el directorio temporal del sistema.
    pub fn nueva() -> Self {
        let ruta = std::env::temp_dir().join(format!("studios-t2-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&ruta).unwrap();
        Self(ruta)
    }

    /// Una ruta dentro de la carpeta.
    pub fn ruta(&self, nombre: &str) -> PathBuf {
        self.0.join(nombre)
    }
}

impl Drop for Carpeta {
    /// Borra la carpeta con todo lo que tenga.
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Falla con un mensaje claro si falta FFmpeg 8, ffprobe, libx264 o libass: sin ellos estas pruebas no pueden decir nada.
pub fn exigir_ffmpeg() {
    let ok = |programa: &str, args: &[&str]| {
        Command::new(programa)
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    assert!(
        ok("ffmpeg", &["-version"]) && ok("ffprobe", &["-version"]),
        "FALTA FFmpeg: instala ffmpeg y ffprobe (versión 8 o la que fije el CI) para correr las pruebas de montaje de Studios"
    );
    let filtros = Command::new("ffmpeg")
        .args(["-hide_banner", "-filters"])
        .output()
        .unwrap();
    let codecs = Command::new("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .output()
        .unwrap();
    let (filtros, codecs) = (
        String::from_utf8_lossy(&filtros.stdout),
        String::from_utf8_lossy(&codecs.stdout),
    );
    assert!(
        filtros.contains(" subtitles "),
        "FALTA libass en FFmpeg: el filtro `subtitles` es obligatorio"
    );
    assert!(
        filtros.contains(" loudnorm "),
        "FALTA el filtro `loudnorm` en FFmpeg"
    );
    assert!(
        codecs.contains("libx264"),
        "FALTA libx264 en FFmpeg: el montaje codifica H.264"
    );
}

/// Genera un video de prueba con `lavfi` (patrón de barras y, si se pide, un tono): MP4 H.264 con AAC.
pub fn generar_video(ruta: &Path, segundos: u32, ancho: u32, alto: u32, con_audio: bool) {
    let video = format!("testsrc2=size={ancho}x{alto}:rate=30:duration={segundos}");
    let audio = format!("sine=frequency=440:sample_rate=48000:duration={segundos}");
    let mut args = vec!["-v", "error", "-y", "-f", "lavfi", "-i", &video];
    if con_audio {
        args.extend(["-f", "lavfi", "-i", &audio, "-c:a", "aac"]);
    }
    args.extend(["-c:v", "libx264", "-pix_fmt", "yuv420p"]);
    let r = Command::new("ffmpeg").args(&args).arg(ruta).output().unwrap();
    assert!(r.status.success(), "no se pudo generar el video de prueba");
}

/// Lo que ffprobe dice de un archivo, como JSON.
pub fn sondear(ruta: &Path) -> serde_json::Value {
    let r = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,codec_name,width,height,avg_frame_rate,sample_rate,duration:format=duration",
            "-of",
            "json",
        ])
        .arg(ruta)
        .output()
        .unwrap();
    serde_json::from_slice(&r.stdout).unwrap()
}

/// El primer flujo de ese tipo (`video` o `audio`) de la respuesta de [`sondear`].
pub fn flujo(sonda: &serde_json::Value, tipo: &str) -> Option<serde_json::Value> {
    sonda["streams"]
        .as_array()?
        .iter()
        .find(|f| f["codec_type"] == tipo)
        .cloned()
}

/// Si la variable `STUDIOS_T2_SALIDAS` apunta a una carpeta, copia allí el MP4 para mirarlo a mano (un fotograma, por ejemplo).
pub fn guardar_copia(video: &Path, nombre: &str) {
    if let Ok(carpeta) = std::env::var("STUDIOS_T2_SALIDAS") {
        std::fs::create_dir_all(&carpeta).unwrap();
        std::fs::copy(video, Path::new(&carpeta).join(nombre)).unwrap();
    }
}

/// Un video con `video` segundos de imagen y `audio` segundos de audio (las dos pistas con duraciones distintas). El contenedor
/// sale de la extensión: `.mp4` y `.mkv` con H.264 y AAC, `.webm` con VP9 y Opus.
pub fn generar_desfasado(ruta: &Path, video: u32, audio: u32) {
    let v = format!("testsrc2=size=640x360:rate=30:duration={video}");
    let a = format!("sine=frequency=440:sample_rate=48000:duration={audio}");
    let codecs: [&str; 4] = match ruta.extension().and_then(|e| e.to_str()) {
        Some("webm") => ["-c:v", "libvpx-vp9", "-c:a", "libopus"],
        _ => ["-c:v", "libx264", "-c:a", "aac"],
    };
    let r = Command::new("ffmpeg")
        .args([
            "-v", "error", "-y", "-f", "lavfi", "-i", &v, "-f", "lavfi", "-i", &a,
        ])
        .args(["-pix_fmt", "yuv420p"])
        .args(codecs)
        .args(["-deadline", "realtime"])
        .arg(ruta)
        .output()
        .unwrap();
    assert!(r.status.success(), "no se pudo generar el video desfasado");
}

/// Un Matroska escrito por una tubería (no se puede volver atrás a escribir la duración): sin etiqueta `DURATION` ni duración
/// del contenedor. `video` segundos de imagen y `audio` de audio.
pub fn generar_mkv_sin_duracion(ruta: &Path, video: u32, audio: u32) {
    let v = format!("testsrc2=size=640x360:rate=30:duration={video}");
    let a = format!("sine=frequency=440:sample_rate=48000:duration={audio}");
    let r = Command::new("ffmpeg")
        .args([
            "-v", "error", "-y", "-f", "lavfi", "-i", &v, "-f", "lavfi", "-i", &a,
        ])
        .args([
            "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-f", "matroska", "-",
        ])
        .output()
        .unwrap();
    assert!(r.status.success(), "no se pudo generar el Matroska sin duración");
    std::fs::write(ruta, r.stdout).unwrap();
}

/// Un MP4 de 6 s con una marca visual y una sonora que ocurren a la vez, a los 3 s: la imagen se pone blanca entre 3,0 y 3,2 s y
/// suena un tono de 1 kHz en ese mismo intervalo. El video tiene cuadros variables (se descarta una parte al azar) y el audio
/// empieza 1 s tarde (`-itsoffset`).
pub fn generar_marcas(ruta: &Path) {
    let v = "color=c=black:s=320x240:r=30:d=6,drawbox=x=0:y=0:w=320:h=240:color=white:t=fill:enable='between(t,3,3.2)',select='lt(random(0),0.7)'";
    let a = "sine=frequency=1000:sample_rate=48000:d=6,volume='if(between(t,2,2.2),1,0)':eval=frame";
    let r = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            v,
            "-itsoffset",
            "1",
            "-f",
            "lavfi",
            "-i",
            a,
        ])
        .args([
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-fps_mode",
            "vfr",
        ])
        .arg(ruta)
        .output()
        .unwrap();
    assert!(r.status.success(), "no se pudo generar el video con marcas");
}

/// En qué segundo de un video a 30 cuadros por segundo se pone blanca la imagen (primer cuadro con brillo medio sobre 128) y en
/// qué segundo suena el tono (primera muestra sobre 3 000, a 8 kHz). Mide la sincronía de imagen y sonido en el archivo final.
pub fn medir_marcas(video: &Path) -> (f64, f64) {
    let imagen = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(video)
        .args(["-an", "-vf", "scale=8:8,format=gray", "-f", "rawvideo", "-"])
        .output()
        .unwrap()
        .stdout;
    let blanco = imagen
        .as_chunks::<64>()
        .0
        .iter()
        .position(|c| c.iter().map(|&b| u32::from(b)).sum::<u32>() / 64 > 128);
    let sonido = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(video)
        .args(["-vn", "-ac", "1", "-ar", "8000", "-f", "s16le", "-"])
        .output()
        .unwrap()
        .stdout;
    let tono = sonido
        .as_chunks::<2>()
        .0
        .iter()
        .position(|m| i16::from_le_bytes(*m).unsigned_abs() > 3000);
    (blanco.unwrap() as f64 / 30.0, tono.unwrap() as f64 / 8000.0)
}

/// Un MP4 de `segundos` con una pista de audio en silencio digital (no es lo mismo que no tener pista).
pub fn generar_silencioso(ruta: &Path, segundos: u32) {
    let v = format!("testsrc2=size=640x360:rate=30:duration={segundos}");
    let a = format!("anullsrc=r=48000:cl=stereo:d={segundos}");
    let r = Command::new("ffmpeg")
        .args([
            "-v", "error", "-y", "-f", "lavfi", "-i", &v, "-f", "lavfi", "-i", &a,
        ])
        .args([
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(ruta)
        .output()
        .unwrap();
    assert!(r.status.success(), "no se pudo generar el video silencioso");
}

/// El SHA-256 de los bytes del archivo según `sha256sum` (de coreutils), en hexadecimal.
pub fn sha256sum(ruta: &Path) -> String {
    let r = Command::new("sha256sum").arg(ruta).output();
    assert!(
        r.is_ok(),
        "FALTA sha256sum (coreutils) para las pruebas de huella"
    );
    let r = r.unwrap();
    String::from_utf8(r.stdout)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .to_owned()
}

/// Un video de 8 s sin duración en ningún lado (escrito por una tubería, como `matroska` o `webm`) y con cuadros variables: se
/// descarta al azar el 40 % de los cuadros (menos los últimos, que siempre quedan) y el audio dura lo mismo.
pub fn generar_sin_duracion_variable(ruta: &Path, formato: &str) {
    let v = "testsrc2=size=640x360:rate=30:duration=8,select='lt(random(0),0.6)+gte(t,7.9)'";
    let a = "sine=frequency=440:sample_rate=48000:duration=8";
    let codecs: [&str; 4] = if formato == "webm" {
        ["-c:v", "libvpx-vp9", "-c:a", "libopus"]
    } else {
        ["-c:v", "libx264", "-c:a", "aac"]
    };
    let r = Command::new("ffmpeg")
        .args([
            "-v", "error", "-y", "-f", "lavfi", "-i", v, "-f", "lavfi", "-i", a,
        ])
        .args(["-pix_fmt", "yuv420p", "-fps_mode", "vfr", "-deadline", "realtime"])
        .args(codecs)
        .args(["-f", formato, "-"])
        .output()
        .unwrap();
    assert!(r.status.success(), "no se pudo generar el video sin duración");
    std::fs::write(ruta, r.stdout).unwrap();
}

/// Un MP4 de 6 s con un hueco de cuadros: solo hay imagen en el primer 0,1 s y desde los 3 s. Una marca visual blanca y un tono de
/// 1 kHz ocurren a la vez entre 3,5 y 3,7 s. Sirve para cortar desde dentro del hueco.
pub fn generar_hueco(ruta: &Path) {
    let v = "color=c=black:s=320x240:r=30:d=6,drawbox=x=0:y=0:w=320:h=240:color=white:t=fill:enable='between(t,3.5,3.7)',select='lt(t,0.1)+gte(t,3)'";
    let a = "sine=frequency=1000:sample_rate=48000:d=6,volume='if(between(t,3.5,3.7),1,0)':eval=frame";
    let r = Command::new("ffmpeg")
        .args([
            "-v", "error", "-y", "-f", "lavfi", "-i", v, "-f", "lavfi", "-i", a,
        ])
        .args([
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-fps_mode",
            "vfr",
        ])
        .arg(ruta)
        .output()
        .unwrap();
    assert!(r.status.success(), "no se pudo generar el video con hueco");
}
