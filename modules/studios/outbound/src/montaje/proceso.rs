//! Lanza un programa externo (FFmpeg, ffprobe o Whisper) con argumentos sueltos, nunca con una línea de shell. La usan
//! `montaje` y `transcripcion`. Cada proceso tiene tiempo máximo y muere si se descarta la tarea (`kill_on_drop`).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use studios_application::ports::outbound::ErrorPaso;
use tokio::process::Command;
use uuid::Uuid;

/// Lo que dejó un proceso que terminó a tiempo. El texto de error del programa nunca sale de aquí: puede traer rutas o
/// contenido de una transcripción, así que solo se informa si estuvo vacío.
#[derive(Debug)]
pub(crate) struct Salida {
    pub exito: bool,
    pub stdout: Vec<u8>,
    pub stderr_vacio: bool,
}

/// Ejecuta `programa` con `argumentos` (y `carpeta` como directorio actual, si se da) y espera hasta `limite`. Sin
/// entrada estándar. Si no arranca devuelve [`ErrorPaso::Servicio`]; si se pasa del tiempo, [`ErrorPaso::Tiempo`] y el
/// proceso se mata al soltarlo. Las llamadas de `montaje` y `transcripcion` interpretan el resultado.
pub(crate) async fn ejecutar(
    programa: &Path,
    argumentos: &[OsString],
    carpeta: Option<&Path>,
    limite: Duration,
) -> Result<Salida, ErrorPaso> {
    let mut orden = Command::new(programa);
    orden
        .args(argumentos)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(carpeta) = carpeta {
        orden.current_dir(carpeta);
    }
    let hijo = orden.spawn().map_err(|e| {
        tracing::warn!(tipo = ?e.kind(), "no arrancó un programa de producción");
        ErrorPaso::Servicio
    })?;
    match tokio::time::timeout(limite, hijo.wait_with_output()).await {
        Err(_) => {
            tracing::warn!(
                segundos = limite.as_secs(),
                "un programa de producción superó su tiempo"
            );
            Err(ErrorPaso::Tiempo)
        }
        Ok(Err(e)) => {
            tracing::warn!(tipo = ?e.kind(), "falló la espera de un programa de producción");
            Err(ErrorPaso::Servicio)
        }
        Ok(Ok(salida)) => Ok(Salida {
            exito: salida.status.success(),
            stdout: salida.stdout,
            stderr_vacio: salida.stderr.iter().all(u8::is_ascii_whitespace),
        }),
    }
}

/// Corre una operación de disco de `std::fs` en el hilo para trabajo bloqueante de Tokio (ARCH-07), sin ocupar a los hilos
/// asíncronos. Un error de disco es [`ErrorPaso::Servicio`] y solo se registra su tipo, nunca la ruta.
pub(crate) async fn bloqueante<T: Send + 'static>(
    operacion: impl FnOnce() -> std::io::Result<T> + Send + 'static,
) -> Result<T, ErrorPaso> {
    match tokio::task::spawn_blocking(operacion).await {
        Ok(Ok(valor)) => Ok(valor),
        Ok(Err(e)) => {
            tracing::warn!(tipo = ?e.kind(), "falló una operación de disco de la producción");
            Err(ErrorPaso::Servicio)
        }
        Err(_) => Err(ErrorPaso::Servicio),
    }
}

/// Una carpeta de trabajo que se borra al soltarla, también si la tarea se cancela a la mitad.
#[derive(Debug)]
pub(crate) struct CarpetaTemporal(PathBuf);

impl CarpetaTemporal {
    /// Crea `base/<prefijo>-<uuid v7>` (y `base` si falta). Si no se puede, es un fallo del servicio.
    pub(crate) async fn crear(base: &Path, prefijo: &str) -> Result<Self, ErrorPaso> {
        let ruta = base.join(format!("{prefijo}-{}", Uuid::now_v7()));
        let a_crear = ruta.clone();
        bloqueante(move || std::fs::create_dir_all(a_crear)).await?;
        Ok(Self(ruta))
    }

    /// La ruta de la carpeta.
    pub(crate) fn ruta(&self) -> &Path {
        &self.0
    }
}

impl Drop for CarpetaTemporal {
    /// Borra la carpeta y lo que tenga; si no se puede, ya no hay nada que hacer.
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Un argumento de texto como `OsString`, para armar listas sin repetir `.into()`.
pub(crate) fn arg(texto: impl Into<OsString>) -> OsString {
    texto.into()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Un proceso que se pasa del tiempo devuelve `Tiempo` y no queda esperando.
    #[tokio::test]
    async fn tiempo_vencido() {
        let r = ejecutar(Path::new("sleep"), &[arg("5")], None, Duration::from_millis(200)).await;
        assert_eq!(r.err(), Some(ErrorPaso::Tiempo));
    }

    /// Un programa que no existe es un fallo de servicio, sin detalle.
    #[tokio::test]
    async fn programa_inexistente() {
        let r = ejecutar(
            Path::new("/no/existe/programa"),
            &[],
            None,
            Duration::from_secs(1),
        )
        .await;
        assert_eq!(r.err(), Some(ErrorPaso::Servicio));
    }

    /// Los argumentos van sueltos: un `;` no se interpreta como shell.
    #[tokio::test]
    async fn argumentos_sin_shell() {
        let r = ejecutar(
            Path::new("echo"),
            &[arg("hola; echo malo")],
            None,
            Duration::from_secs(2),
        )
        .await;
        assert_eq!(r.map(|s| s.stdout).ok(), Some(b"hola; echo malo\n".to_vec()));
    }
}
