//! El kit solo recibe fotos autorizadas. Los archivos originales y sus metadatos no se distribuyen.
use archivos_api::{ArchivoId, ContenidoArchivo, LeerArchivo};
use generador_application::Error;
use kernel::EmpresaId;
use serde_json::Value;
use std::fmt::Write;
use std::{
    process::{Command, Stdio},
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

const MAX_FOTOS: usize = 1024 * 1024;
const ERROR: Error = Error::Dato("fotos", "No se pudo preparar la foto autorizada como WebP.");
const PESO: Error = Error::Dato("fotos", "El peso de las fotos supera el límite de la portada.");

/// Exige un decodificador conocido y una sola imagen. El proceso no recibe rutas ni argumentos del pedido.
async fn optimizar(f: ContenidoArchivo) -> Result<Vec<u8>, Error> {
    let codec = match f.tipo_mime.as_str() {
        "image/png" => "png",
        "image/jpeg" => "mjpeg",
        "image/webp" => "webp",
        _ => return Err(ERROR),
    };
    let mut cmd = Command::new("ffmpeg");
    cmd.args([
        "-nostdin",
        "-loglevel",
        "error",
        "-max_alloc",
        "67108864",
        "-protocol_whitelist",
        "pipe",
        "-f",
        "image2pipe",
        "-vcodec",
        codec,
        "-threads",
        "1",
        "-i",
        "pipe:0",
        "-map_metadata",
        "-1",
        "-frames:v",
        "1",
        "-vf",
        "scale='min(2000,iw)':'min(2000,ih)':force_original_aspect_ratio=decrease",
        "-c:v",
        "libwebp",
        "-quality",
        "82",
        "-threads",
        "1",
        "-f",
        "webp",
        "pipe:1",
    ])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    let mut proceso = tokio::process::Command::from(cmd)
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| ERROR)?;
    let mut entrada = proceso.stdin.take().ok_or(ERROR)?;
    let mut salida = proceso.stdout.take().ok_or(ERROR)?.take(MAX_FOTOS as u64 + 1);
    let mut bytes = Vec::new();
    let escribir = async move { entrada.write_all(&f.bytes).await };
    tokio::try_join!(escribir, salida.read_to_end(&mut bytes)).map_err(|_| ERROR)?;
    if bytes.len() > MAX_FOTOS {
        return Err(PESO);
    }
    if !proceso.wait().await.map_err(|_| ERROR)?.success()
        || !bytes.starts_with(b"RIFF")
        || bytes.get(8..12) != Some(b"WEBP")
    {
        return Err(ERROR);
    }
    Ok(bytes)
}

/// Solo el trabajador abre los archivos. Reemplaza cada id privado por el contenido optimizado.
pub(super) async fn preparar(
    c: &mut Value,
    empresa: EmpresaId,
    lector: Option<&impl LeerArchivo>,
) -> Result<crate::revision::Sitio, Error> {
    let mut medios = crate::revision::Sitio::new();
    let fotos = c["fotos"].as_array_mut().ok_or(ERROR)?;
    let mut peso = 0;
    for (indice, foto) in fotos.iter_mut().enumerate() {
        let archivo = Uuid::parse_str(foto["archivo"].take().as_str().ok_or(ERROR)?).map_err(|_| ERROR)?;
        let f = lector
            .ok_or(ERROR)?
            .leer(empresa, ArchivoId::desde(archivo))
            .await?
            .ok_or(ERROR)?;
        let webp = tokio::time::timeout(Duration::from_secs(10), optimizar(f))
            .await
            .map_err(|_| ERROR)??;
        // RFC 2397 permite la forma %HH sin depender del codificador reservado a IA.
        peso += webp.len() * 3;
        if peso > MAX_FOTOS {
            return Err(PESO);
        }
        let mut texto = String::with_capacity(webp.len() * 3);
        for byte in &webp {
            write!(texto, "%{byte:02X}").map_err(|_| ERROR)?;
        }
        foto["webp"] = texto.into();
        foto["src"] =
            crate::kit::activos::agregar(&mut medios, &format!("medios/foto-{}.webp", indice + 1), webp)
                .into();
    }
    Ok(medios)
}
