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

/// Un MP4 con `video` segundos de imagen y `audio` segundos de audio (las dos pistas con duraciones distintas).
pub fn generar_desfasado(ruta: &Path, video: u32, audio: u32) {
    let v = format!("testsrc2=size=640x360:rate=30:duration={video}");
    let a = format!("sine=frequency=440:sample_rate=48000:duration={audio}");
    let r = Command::new("ffmpeg")
        .args([
            "-v", "error", "-y", "-f", "lavfi", "-i", &v, "-f", "lavfi", "-i", &a,
        ])
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"])
        .arg(ruta)
        .output()
        .unwrap();
    assert!(r.status.success(), "no se pudo generar el video desfasado");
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
