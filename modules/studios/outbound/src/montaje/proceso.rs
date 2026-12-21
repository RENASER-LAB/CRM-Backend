//! Lanza un programa externo (FFmpeg, ffprobe o Whisper) con argumentos sueltos, nunca con una línea de shell. La usan
//! `montaje` y `transcripcion`. Cada proceso corre en su propio grupo, con el entorno vaciado salvo lo mínimo, con tiempo
//! máximo y con tope a lo que se guarda de su salida. Al vencer el tiempo o cancelarse la tarea muere el grupo entero.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Stdio;
use std::time::Duration;
use studios_application::ports::outbound::ErrorPaso;
use tokio::io::{AsyncRead, ReadBuf};
use tokio::process::Command;
use uuid::Uuid;

/// Lo único que un programa hereda del entorno del servicio: dónde buscar programas, la casa, el idioma y las carpetas de
/// caché y de fuentes. Nada de claves ni de la configuración del servicio (`DATABASE_URL`, tokens…).
const ENTORNO_PERMITIDO: [&str; 13] = [
    "PATH",
    "HOME",
    "LANG",
    "LC_ALL",
    "TMPDIR",
    "XDG_CACHE_HOME",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "HF_HOME",
    "HF_HUB_OFFLINE",
    "FONTCONFIG_PATH",
    "FONTCONFIG_FILE",
    "LD_LIBRARY_PATH",
];
/// Cuánto de stdout y de stderr se guarda como máximo (el resto se lee y se descarta para no trabar al programa).
const TOPE_SALIDA: usize = 256 * 1024;
/// Espera máxima a que se cierren las tuberías de un programa que ya terminó.
const ESPERA_TUBERIAS: Duration = Duration::from_secs(5);

/// Lo que dejó un proceso que terminó a tiempo. El texto de error del programa nunca sale de aquí: puede traer rutas o
/// contenido de una transcripción, así que solo se informa si estuvo vacío.
#[derive(Debug)]
pub(crate) struct Salida {
    pub exito: bool,
    pub stdout: Vec<u8>,
    pub stderr_vacio: bool,
}

/// Lee una tubería hasta el final: guarda los primeros [`TOPE_SALIDA`] bytes, descarta el resto y dice si hubo algo más que
/// espacios. Se lee siempre completa para que el programa nunca se quede esperando que alguien vacíe su salida.
async fn leer_con_tope<R: AsyncRead + Unpin>(mut lector: R) -> (Vec<u8>, bool) {
    let (mut guardado, mut hubo_texto) = (Vec::new(), false);
    let mut bloque = [0_u8; 8192];
    loop {
        let mut buf = ReadBuf::new(&mut bloque);
        let leido = std::future::poll_fn(|cx| Pin::new(&mut lector).poll_read(cx, &mut buf)).await;
        let datos = buf.filled();
        if leido.is_err() || datos.is_empty() {
            return (guardado, hubo_texto);
        }
        hubo_texto |= datos.iter().any(|b| !b.is_ascii_whitespace());
        let cabe = TOPE_SALIDA.saturating_sub(guardado.len()).min(datos.len());
        guardado.extend_from_slice(&datos[..cabe]);
    }
}

/// La orden que mata a un grupo de procesos: `kill -KILL -- -<grupo>`. La biblioteca estándar no manda señales a un grupo y
/// `unsafe` está prohibido, así que se usa el programa `kill`. Es la única forma de armarla: la usan [`GrupoDeProcesos::matar`]
/// (async) y el `Drop` (último recurso).
fn orden_matar(grupo: u32) -> std::process::Command {
    let mut orden = std::process::Command::new("kill");
    orden
        .args(["-KILL", "--"])
        .arg(format!("-{grupo}"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    orden
}

/// El grupo de procesos de un programa (su líder tiene el mismo número). Se mata siempre al terminar el programa, también tras
/// una salida normal, para que no queden nietos vivos; y si se suelta armado (la tarea se canceló), el `Drop` lo mata.
struct GrupoDeProcesos(Option<u32>);

impl GrupoDeProcesos {
    /// Mata al grupo y lo desarma. Es async para no bloquear un hilo de Tokio; si `kill` no existe, queda `kill_on_drop`.
    async fn matar(&mut self) {
        if let Some(grupo) = self.0.take() {
            let _ = Command::from(orden_matar(grupo)).status().await;
        }
    }
}

impl Drop for GrupoDeProcesos {
    /// Solo actúa si la tarea se canceló a mitad. Dentro de un runtime de Tokio manda la orden a un hilo de trabajo bloqueante
    /// (no se espera aquí); sin runtime la ejecuta en el momento. Así sigue habiendo garantía al cancelar sin bloquear un hilo asíncrono.
    fn drop(&mut self) {
        if let Some(grupo) = self.0.take() {
            match tokio::runtime::Handle::try_current() {
                Ok(runtime) => {
                    runtime.spawn_blocking(move || orden_matar(grupo).status());
                }
                Err(_) => {
                    let _ = orden_matar(grupo).status();
                }
            }
        }
    }
}

/// Ejecuta `programa` con `argumentos` (y `carpeta` como directorio actual, si se da) y espera hasta `limite`. Sin entrada
/// estándar, con el entorno de [`ENTORNO_PERMITIDO`] y en su propio grupo. Si no arranca devuelve [`ErrorPaso::Servicio`]; si se
/// pasa del tiempo, [`ErrorPaso::Tiempo`] y el grupo entero muere. Las llamadas de `montaje` y `transcripcion` interpretan el
/// resultado.
pub(crate) async fn ejecutar(
    programa: &Path,
    argumentos: &[OsString],
    carpeta: Option<&Path>,
    limite: Duration,
) -> Result<Salida, ErrorPaso> {
    let mut orden = Command::new(programa);
    orden
        .args(argumentos)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true);
    for nombre in ENTORNO_PERMITIDO {
        if let Some(valor) = std::env::var_os(nombre) {
            orden.env(nombre, valor);
        }
    }
    if let Some(carpeta) = carpeta {
        orden.current_dir(carpeta);
    }
    let mut hijo = orden.spawn().map_err(|e| {
        tracing::warn!(tipo = ?e.kind(), "no arrancó un programa de producción");
        ErrorPaso::Servicio
    })?;
    let mut grupo = GrupoDeProcesos(hijo.id());
    let (Some(salida), Some(errores)) = (hijo.stdout.take(), hijo.stderr.take()) else {
        return Err(ErrorPaso::Servicio);
    };
    let (lee_salida, lee_errores) = (
        tokio::spawn(leer_con_tope(salida)),
        tokio::spawn(leer_con_tope(errores)),
    );
    let estado = match tokio::time::timeout(limite, hijo.wait()).await {
        Ok(Ok(estado)) => estado,
        otro => {
            grupo.matar().await;
            let _ = hijo.wait().await;
            lee_salida.abort();
            lee_errores.abort();
            return match otro {
                Err(_) => {
                    tracing::warn!(
                        segundos = limite.as_secs(),
                        "un programa de producción superó su tiempo"
                    );
                    Err(ErrorPaso::Tiempo)
                }
                _ => Err(ErrorPaso::Servicio),
            };
        }
    };
    grupo.matar().await;
    let Ok((Ok((stdout, _)), Ok((_, hubo_error)))) =
        tokio::time::timeout(ESPERA_TUBERIAS, async { tokio::join!(lee_salida, lee_errores) }).await
    else {
        tracing::warn!("las tuberías de un programa de producción no se cerraron");
        return Err(ErrorPaso::Servicio);
    };
    Ok(Salida {
        exito: estado.success(),
        stdout,
        stderr_vacio: !hubo_error,
    })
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

/// Una carpeta de trabajo. Se borra con [`CarpetaTemporal::borrar`] (async, sin bloquear Tokio); si la tarea se cancela y
/// nadie la borró, `Drop` la borra de forma síncrona como último recurso.
#[derive(Debug)]
pub(crate) struct CarpetaTemporal {
    ruta: PathBuf,
    borrada: bool,
}

impl CarpetaTemporal {
    /// Crea `base/<prefijo>-<uuid v7>` (y `base` si falta). Si no se puede, es un fallo del servicio.
    pub(crate) async fn crear(base: &Path, prefijo: &str) -> Result<Self, ErrorPaso> {
        let ruta = base.join(format!("{prefijo}-{}", Uuid::now_v7()));
        let a_crear = ruta.clone();
        bloqueante(move || std::fs::create_dir_all(a_crear)).await?;
        Ok(Self { ruta, borrada: false })
    }

    /// La ruta de la carpeta.
    pub(crate) fn ruta(&self) -> &Path {
        &self.ruta
    }

    /// Borra la carpeta y lo que tenga, fuera de los hilos asíncronos. Si no se puede, ya no hay nada que hacer.
    pub(crate) async fn borrar(mut self) {
        self.borrada = true;
        let ruta = self.ruta.clone();
        let _ = bloqueante(move || std::fs::remove_dir_all(ruta)).await;
    }
}

impl Drop for CarpetaTemporal {
    /// Último recurso al cancelarse la tarea: borra la carpeta de forma síncrona si [`CarpetaTemporal::borrar`] no lo hizo.
    fn drop(&mut self) {
        if !self.borrada {
            let _ = std::fs::remove_dir_all(&self.ruta);
        }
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

    // Seguridad: el programa no hereda las variables del servicio (cargo pone `CARGO_MANIFEST_DIR` en el proceso de pruebas).
    #[tokio::test]
    async fn el_entorno_va_vaciado() {
        assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());
        let r = ejecutar(Path::new("env"), &[], None, Duration::from_secs(5))
            .await
            .unwrap();
        let vars = String::from_utf8_lossy(&r.stdout).into_owned();
        assert!(
            !vars.contains("CARGO_MANIFEST_DIR") && !vars.contains("CARGO_PKG"),
            "{vars}"
        );
        assert!(vars.contains("PATH="), "el programa necesita PATH");
    }

    // Seguridad: al vencer el tiempo muere también el nieto, no solo el hijo directo.
    #[tokio::test]
    async fn al_vencer_el_tiempo_muere_el_grupo() {
        let pid = std::env::temp_dir().join(format!("studios-grupo-{}.pid", Uuid::now_v7()));
        let guion = format!("sleep 33 & echo $! > {}; wait", pid.display());
        let inicio = std::time::Instant::now();
        let r = ejecutar(
            Path::new("sh"),
            &[arg("-c"), arg(guion)],
            None,
            Duration::from_millis(700),
        )
        .await;
        assert_eq!(r.err(), Some(ErrorPaso::Tiempo));
        assert!(
            inicio.elapsed() < Duration::from_secs(8),
            "esperó {:?} a que terminara el nieto",
            inicio.elapsed()
        );
        let nieto = std::fs::read_to_string(&pid).unwrap().trim().to_owned();
        let proc = PathBuf::from(format!("/proc/{nieto}"));
        let mut vivo = true;
        for _ in 0..30 {
            vivo = proc.exists();
            if !vivo {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let _ = std::fs::remove_file(&pid);
        assert!(!vivo, "el proceso nieto {nieto} sigue vivo");
    }

    // Seguridad: tras una salida normal tampoco quedan nietos vivos (y su tubería abierta no cuelga al programa).
    #[tokio::test]
    async fn tras_una_salida_normal_no_quedan_nietos() {
        let pid = std::env::temp_dir().join(format!("studios-nieto-{}.pid", Uuid::now_v7()));
        let guion = format!("sleep 34 & echo $! > {}", pid.display());
        let inicio = std::time::Instant::now();
        let r = ejecutar(
            Path::new("sh"),
            &[arg("-c"), arg(guion)],
            None,
            Duration::from_secs(20),
        )
        .await
        .unwrap();
        assert!(
            r.exito && inicio.elapsed() < Duration::from_secs(4),
            "tardó {:?}",
            inicio.elapsed()
        );
        let nieto = std::fs::read_to_string(&pid).unwrap().trim().to_owned();
        let proc = PathBuf::from(format!("/proc/{nieto}"));
        let mut vivo = true;
        for _ in 0..30 {
            vivo = proc.exists();
            if !vivo {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let _ = std::fs::remove_file(&pid);
        assert!(!vivo, "el proceso nieto {nieto} sigue vivo");
    }

    // Seguridad: una salida enorme se acota y el programa no se traba.
    #[tokio::test]
    async fn la_salida_tiene_tope() {
        let orden = [
            arg("-c"),
            arg("head -c 5000000 /dev/zero | tr '\\0' a; head -c 3000000 /dev/zero | tr '\\0' b >&2"),
        ];
        let r = ejecutar(Path::new("sh"), &orden, None, Duration::from_secs(20))
            .await
            .unwrap();
        assert!(r.exito && r.stdout.len() == TOPE_SALIDA && !r.stderr_vacio);
    }
}
