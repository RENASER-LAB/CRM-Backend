//! Imágenes sintéticas del ensayo. No usa cuentas de IA ni imágenes reales del ponente.
use archivos_api::{ErrorGuardarArchivo, GuardarArchivo};
use generador_application::{Error, Trabajo};
use kernel::ErrorAlmacen;
use std::time::Duration;
use uuid::Uuid;

/// Cada posición conserva sus colores al repetir la reserva del trabajo.
pub(super) async fn foto(t: &Trabajo, numero: u8) -> Result<Vec<u8>, Error> {
    let fallo = Error::Dato("fotos", "No se pudo crear la imagen de ensayo.");
    let id = t.id.as_bytes();
    let fondo = format!("color=c=0x{:02X}{:02X}{:02X}:s=480x600", id[15], id[14], id[13]);
    let borde = format!(
        "drawbox=x=32:y=32:w=416:h=536:c=white:t=3,drawbox=x=65:y={}:w=350:h=60:c=0x{:02X}{:02X}{:02X}:t=fill",
        120 + u16::from(numero) * 110,
        id[12],
        id[11],
        id[10]
    );
    let resultado = tokio::time::timeout(
        Duration::from_secs(10),
        tokio::process::Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                &fondo,
                "-vf",
                &borde,
                "-frames:v",
                "1",
                "-threads",
                "1",
                "-c:v",
                "png",
                "-f",
                "image2pipe",
                "pipe:1",
            ])
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()
    .and_then(Result::ok)
    .filter(|r| {
        r.status.success() && r.stdout.starts_with(b"\x89PNG\r\n\x1a\n") && r.stdout.len() < 1024 * 1024
    })
    .ok_or(fallo)?;
    Ok(resultado.stdout)
}

/// Persiste la propuesta ya autorizada en la empresa de quien la solicitó.
pub(super) async fn guardar(
    t: &Trabajo,
    png: Vec<u8>,
    archivos: Option<&impl GuardarArchivo>,
) -> Result<Uuid, Error> {
    let escritor = archivos.ok_or(ErrorAlmacen::NoDisponible)?;
    escritor
        .guardar(t.destino.empresa, png, "image/png", Some(t.usuario.valor()))
        .await
        .map(|id| id.valor())
        .map_err(|error| match error {
            ErrorGuardarArchivo::Almacen(e) => Error::Almacen(e),
            _ => Error::Dato("fotos", "La imagen de ensayo no es válida."),
        })
}
