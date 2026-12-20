//! Transcripción con Whisper (spec 041, R6): [`TranscriptorWhisper`] implementa el puerto [`Transcriptor`] ejecutando un
//! programa configurable (el intérprete de Python y el script de `integrations/whisper/words.py`, que usa faster-whisper
//! en local y sin red). Se lanza con `montaje::proceso` (argumentos sueltos, tiempo máximo) y su JSON se lee con un DTO
//! propio cuyos tiempos se validan antes de entregarlos como [`Palabra`]. `apps/api` lo construye con [`ConfigWhisper`].

use crate::montaje::proceso::{CarpetaTemporal, arg, bloqueante, ejecutar};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::time::Duration;
use studios_application::ports::outbound::{ErrorPaso, Transcriptor};
use studios_domain::Palabra;

/// El JSON de salida no puede pesar más que esto (20 MB): una hora de voz son unos 600 KB.
const JSON_MAXIMO_BYTES: u64 = 20 * 1024 * 1024;
/// Palabras como máximo por video: más es un archivo roto o hostil.
const PALABRAS_MAXIMAS: usize = 200_000;
/// Un video no dura más que esto (24 horas), en milisegundos.
const DURACION_MAXIMA_MS: f64 = 86_400_000.0;
/// Largo máximo de una palabra, en caracteres.
const LARGO_PALABRA: usize = 100;
/// Nombre del archivo donde el programa escribe las palabras.
const ARCHIVO_SALIDA: &str = "palabras.json";

/// Cómo se ejecuta Whisper. Lo arma `apps/api` desde su configuración.
#[derive(Debug, Clone)]
pub struct ConfigWhisper {
    /// El intérprete (por ejemplo, `.venv-whisper/bin/python`).
    pub interprete: PathBuf,
    /// El script que escribe el JSON (`words.py`): recibe el video y la ruta de salida.
    pub script: PathBuf,
    /// Carpeta donde se crean las carpetas de trabajo temporales.
    pub carpeta_trabajo: PathBuf,
    /// Tiempo máximo de una transcripción.
    pub tiempo: Duration,
}

/// Una palabra como la escribe `words.py`: texto y segundos de inicio y de fin. Un DTO propio: lo que no esté aquí se ignora.
#[derive(Debug, Deserialize)]
struct PalabraJson {
    text: String,
    start: f64,
    end: f64,
}

/// El transcriptor sobre el programa Whisper.
#[derive(Debug, Clone)]
pub struct TranscriptorWhisper {
    config: ConfigWhisper,
}

impl TranscriptorWhisper {
    /// Crea el transcriptor con su configuración.
    pub fn nuevo(config: ConfigWhisper) -> Self {
        Self { config }
    }
}

/// Segundos a milisegundos enteros; `None` si no es un número finito entre 0 y 24 horas.
fn a_ms(segundos: f64) -> Option<u32> {
    let ms = (segundos * 1000.0).round();
    if !ms.is_finite() || !(0.0..=DURACION_MAXIMA_MS).contains(&ms) {
        return None;
    }
    u32::try_from(ms as u64).ok()
}

/// Lee y valida el JSON de Whisper: cada palabra con tiempos finitos, fin después de inicio y cada inicio no antes del
/// anterior. Las palabras vacías se descartan y el texto se recorta. Un JSON roto o con tiempos imposibles es
/// [`ErrorPaso::Invalido`]. La usa [`TranscriptorWhisper::transcribir`].
pub(crate) fn leer_palabras(json: &[u8]) -> Result<Vec<Palabra>, ErrorPaso> {
    let malo = ErrorPaso::Invalido("la transcripción tiene un formato o unos tiempos inválidos");
    let crudas: Vec<PalabraJson> = serde_json::from_slice(json).map_err(|_| malo.clone())?;
    if crudas.len() > PALABRAS_MAXIMAS {
        return Err(malo);
    }
    let mut palabras: Vec<Palabra> = Vec::with_capacity(crudas.len());
    for cruda in crudas {
        let (Some(inicio_ms), Some(fin_ms)) = (a_ms(cruda.start), a_ms(cruda.end)) else {
            return Err(malo);
        };
        if fin_ms < inicio_ms
            || palabras
                .last()
                .is_some_and(|anterior| inicio_ms < anterior.inicio_ms)
        {
            return Err(malo);
        }
        let texto: String = cruda
            .text
            .chars()
            .filter(|c| !c.is_control())
            .take(LARGO_PALABRA)
            .collect();
        if !texto.trim().is_empty() {
            palabras.push(Palabra {
                texto: texto.trim().to_owned(),
                inicio_ms,
                fin_ms,
            });
        }
    }
    Ok(palabras)
}

/// Lee el archivo si pesa hasta [`JSON_MAXIMO_BYTES`]; `None` si pesa más. Es bloqueante: se llama con [`bloqueante`].
fn leer_acotado(ruta: &Path) -> std::io::Result<Option<Vec<u8>>> {
    if std::fs::metadata(ruta)?.len() > JSON_MAXIMO_BYTES {
        return Ok(None);
    }
    std::fs::read(ruta).map(Some)
}

impl Transcriptor for TranscriptorWhisper {
    /// Corre el script de Whisper sobre el video y lee su JSON con [`leer_palabras`]. Una salida que no termina bien es
    /// [`ErrorPaso::Servicio`] (se puede reintentar); el texto de error del programa no se registra.
    async fn transcribir(&self, video: &Path) -> Result<Vec<Palabra>, ErrorPaso> {
        if !video.is_absolute() || !video.is_file() {
            return Err(ErrorPaso::Invalido("el video no está en el disco"));
        }
        let carpeta = CarpetaTemporal::crear(&self.config.carpeta_trabajo, "transcripcion").await?;
        let salida = carpeta.ruta().join(ARCHIVO_SALIDA);
        let args = [
            arg(self.config.script.as_os_str()),
            arg(video.as_os_str()),
            arg(salida.as_os_str()),
        ];
        let resultado = ejecutar(
            &self.config.interprete,
            &args,
            Some(carpeta.ruta()),
            self.config.tiempo,
        )
        .await?;
        if !resultado.exito {
            tracing::warn!("el programa de transcripción terminó con error");
            return Err(ErrorPaso::Servicio);
        }
        let json = bloqueante(move || leer_acotado(&salida)).await?;
        leer_palabras(&json.ok_or(ErrorPaso::Invalido("la transcripción pesa demasiado"))?)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Un JSON correcto pasa a milisegundos y se limpia el texto.
    #[test]
    fn lee_palabras_validas() {
        let p = leer_palabras(br#"[{"text":" hola ","start":0.5,"end":0.9},{"text":"","start":1,"end":1.2},{"text":"mundo","start":1.2,"end":1.6}]"#);
        assert_eq!(p.map(|v| v.len()).ok(), Some(2));
    }

    // Seguridad: tiempos imposibles o JSON de otra forma se rechazan.
    #[test]
    fn rechaza_tiempos_y_formas_invalidas() {
        for malo in [
            r#"[{"text":"a","start":2,"end":1}]"#,
            r#"[{"text":"a","start":-1,"end":1}]"#,
            r#"[{"text":"a","start":1e12,"end":1e12}]"#,
            r#"[{"text":"a","start":2,"end":3},{"text":"b","start":1,"end":1.5}]"#,
            r#"{"text":"a"}"#,
            r#"[{"text":"a","start":"x","end":1}]"#,
            "no es json",
        ] {
            assert!(
                matches!(leer_palabras(malo.as_bytes()), Err(ErrorPaso::Invalido(_))),
                "{malo}"
            );
        }
    }
}
