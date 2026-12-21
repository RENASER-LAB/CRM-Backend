//! Solo se empaquetan las versiones convertidas de los videos autorizados. Nunca salen las rutas del almacén.
use crate::revision::Sitio;
use archivos_api::{ArchivoId, LeerArchivo};
use generador_application::Error;
use kernel::EmpresaId;
use serde_json::{Value, json};
use std::{
    process::{Command, Stdio},
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

const INVALIDO: Error = Error::Dato("videos", "No se encontró el video autorizado de la marca.");
const MAXIMO: usize = 30 * 1024 * 1024;

/// FFmpeg solo recibe el video en la entrada estándar. Se limitan protocolos, memoria y tamaño de la salida.
async fn convertir(mut orden: Command, original: &[u8], poster: bool) -> Option<Vec<u8>> {
    orden.args([
        "-nostdin",
        "-loglevel",
        "error",
        "-max_alloc",
        "67108864",
        "-protocol_whitelist",
        "pipe",
        "-f",
        "mov",
        "-threads",
        "1",
        "-i",
        "pipe:0",
        "-map",
        "0:v:0",
        "-map_metadata",
        "-1",
        "-an",
        "-vf",
        "scale='min(1280,iw)':'min(720,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2",
        "-threads",
        "1",
    ]);
    if poster {
        orden.args(["-frames:v", "1", "-c:v", "mjpeg", "-f", "image2pipe"]);
    } else {
        orden.args([
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-pix_fmt",
            "yuv420p",
            "-b:v",
            "2500k",
            "-movflags",
            "+frag_keyframe+empty_moov",
            "-f",
            "mp4",
        ]);
    }
    orden
        .arg("pipe:1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut proceso = tokio::process::Command::from(orden)
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    let mut entrada = proceso.stdin.take()?;
    let limite = if poster { 1024 * 1024 } else { MAXIMO };
    let mut salida = proceso.stdout.take()?.take(limite as u64 + 1);
    let mut bytes = Vec::new();
    let escribir = async move {
        match entrada.write_all(original).await {
            Err(e) if poster && e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
            otro => otro,
        }
    };
    tokio::try_join!(escribir, salida.read_to_end(&mut bytes)).ok()?;
    if bytes.len() > limite || !proceso.wait().await.ok()?.success() {
        return None;
    }
    let formato = if poster {
        bytes.starts_with(&[255, 216, 255]) && bytes.ends_with(&[255, 217])
    } else {
        bytes.get(4..8) == Some(b"ftyp")
    };
    formato.then_some(bytes)
}

/// Un póster fallido impide publicar un video a medias. Ambos archivos comparten el plazo de conversión.
async fn transcodificar(original: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let mp4 = convertir(Command::new("ffmpeg"), original, false).await?;
    let jpeg = convertir(Command::new("ffmpeg"), &mp4, true).await?;
    Some((mp4, jpeg))
}

/// Se conserva el orden del pedido incluso si se omite una conversión. El kit solo conoce rutas públicas.
pub(super) async fn preparar(
    c: &mut Value,
    empresa: EmpresaId,
    lector: Option<&impl LeerArchivo>,
    avisos: &mut Vec<String>,
) -> Result<Sitio, Error> {
    let mut medios = Sitio::new();
    let mut videos = Vec::new();
    let archivos = c["archivos_video"].take();
    let mut peso = 0;
    let fin = tokio::time::Instant::now() + Duration::from_secs(25);
    for (n, datos) in archivos.as_array().into_iter().flatten().enumerate() {
        let archivo = Uuid::parse_str(datos[1].as_str().ok_or(INVALIDO)?).map_err(|_| INVALIDO)?;
        let f = lector
            .ok_or(INVALIDO)?
            .leer(empresa, ArchivoId::desde(archivo))
            .await?
            .ok_or(INVALIDO)?;
        if f.tipo_mime != "video/mp4" {
            return Err(INVALIDO);
        }
        let Some((mp4, jpeg)) = tokio::time::timeout_at(fin, transcodificar(&f.bytes))
            .await
            .ok()
            .flatten()
        else {
            avisos.push(format!(
                "Se omitió el video {} porque FFmpeg no pudo convertirlo.",
                n + 1
            ));
            continue;
        };
        peso += mp4.len() + jpeg.len();
        if peso > MAXIMO {
            return Err(Error::Dato(
                "videos",
                "El peso de los videos supera el límite del paquete.",
            ));
        }
        let src = crate::kit::activos::agregar(&mut medios, &format!("medios/video-{}.mp4", n + 1), mp4);
        let poster =
            crate::kit::activos::agregar(&mut medios, &format!("medios/video-{}-poster.jpg", n + 1), jpeg);
        videos.push(json!({"src":src,"poster":poster}));
    }
    if !videos.is_empty() {
        avisos.push("El video ligero se entrega sin sonido, como en el sitio original.".into());
    }
    c["videos"] = Value::Array(videos);
    Ok(medios)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use archivos_api::ContenidoArchivo;
    use kernel::ErrorAlmacen;
    struct Lector(Vec<u8>);
    impl LeerArchivo for Lector {
        /// Un segundo registro a propósito ilegible entre los dos videos válidos.
        async fn leer(&self, _: EmpresaId, id: ArchivoId) -> Result<Option<ContenidoArchivo>, ErrorAlmacen> {
            Ok(Some(ContenidoArchivo {
                bytes: if id.valor().is_nil() {
                    vec![]
                } else {
                    self.0.clone()
                },
                tipo_mime: "video/mp4".into(),
            }))
        }
    }

    /// FFmpeg exige una pista real de sonido. La comprobación falla si se conserva audio por accidente.
    async fn con_audio(entrada: &[u8]) -> std::io::Result<bool> {
        let mut proceso = tokio::process::Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-protocol_whitelist",
                "pipe",
                "-f",
                "mov",
                "-i",
                "pipe:0",
                "-map",
                "0:a:0",
                "-frames:a",
                "1",
                "-f",
                "null",
                "-",
            ])
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        if let Some(mut datos) = proceso.stdin.take() {
            datos.write_all(entrada).await?;
        }
        Ok(proceso.wait().await?.success())
    }

    /// El ensayo produce un solo fotograma local de 1080p y comprueba las dimensiones finales del póster.
    #[tokio::test]
    async fn transforma_y_omite_sin_conversor() -> Result<(), Box<dyn std::error::Error>> {
        // Aceptación: 033-R12
        // Seguridad: ni un nombre de archivo ni datos del pedido se usan como argumento de FFmpeg.
        assert!(
            convertir(Command::new("no-hay-ffmpeg-en-el-ensayo"), b"", false)
                .await
                .is_none()
        );
        let original = Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=blue:s=1920x1080:r=1",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=1",
                "-c:a",
                "aac",
                "-t",
                "1",
                "-threads",
                "1",
                "-movflags",
                "+frag_keyframe+empty_moov",
                "-f",
                "mp4",
                "pipe:1",
            ])
            .output();
        if original
            .as_ref()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        {
            let mut c = json!({"archivos_video":[[Uuid::now_v7(),Uuid::now_v7()]]});
            let mut avisos = Vec::new();
            let medios = preparar(
                &mut c,
                EmpresaId::desde(Uuid::now_v7()),
                Some(&Lector(vec![])),
                &mut avisos,
            )
            .await
            .map_err(|e| format!("{e:?}"))?;
            assert!(medios.is_empty());
            assert_eq!(avisos.len(), 1);
            return Ok(());
        }
        let original = original?;
        assert!(original.status.success());
        assert!(con_audio(&original.stdout).await?);
        let mut avisos = Vec::new();
        let ids = [Uuid::now_v7(), Uuid::nil(), Uuid::now_v7()].map(|id| (Uuid::now_v7(), id));
        let mut c = json!({"archivos_video":ids});
        let medios = preparar(
            &mut c,
            EmpresaId::desde(Uuid::now_v7()),
            Some(&Lector(original.stdout)),
            &mut avisos,
        )
        .await
        .map_err(|e| format!("{e:?}"))?;
        assert_eq!(medios.len(), 4);
        assert_eq!(avisos.len(), 2);
        assert!(avisos.iter().any(|a| a.contains("sin sonido")));
        let primero = c["videos"][0]["src"].as_str().ok_or("Falta el video")?;
        let segundo = c["videos"][1]["src"].as_str().ok_or("Falta el segundo video")?;
        assert!(!con_audio(&medios[primero]).await?);
        assert!(primero.ends_with("/medios/video-1.mp4") && segundo.ends_with("/medios/video-3.mp4"));
        let poster = &medios[c["videos"][0]["poster"].as_str().ok_or("Falta el póster")?];
        let marco = poster
            .windows(2)
            .position(|m| m == [255, 192])
            .ok_or("Falta el marco JPEG")?;
        assert_eq!(&poster[marco + 5..marco + 9], &[2, 208, 5, 0]);
        Ok(())
    }
}
