//! Monta un plan en un MP4: valida los materiales, renderiza cada corte a un intermedio exacto (un decodificador a la vez),
//! los une, nivela el audio, quema los subtítulos y codifica el MP4 final con [`super::filtros`]. Trabaja en una carpeta
//! temporal junto al destino y solo al terminar bien mueve el archivo (`rename`): nunca queda un MP4 a medias en el destino.
//! Lo llama [`super::MontadorFfmpeg::montar`].

use super::filtros::{
    ARCHIVO_LISTA, ARCHIVO_PARCIAL, ARCHIVO_SUBTITULOS, argumentos_corte, argumentos_final, ids_unicos,
    lista_concat, nombre_intermedio, tramos,
};
use super::proceso::{CarpetaTemporal, arg, bloqueante, ejecutar};
use super::sonda::sondear;
use super::{ConfigMontaje, subtitulos};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use studios_application::ports::outbound::{ErrorPaso, MaterialParaMontar, VideoMontado};
use studios_domain::{Formato, PlanEdicion};
use uuid::Uuid;

/// Cuánto puede pasarse un corte del final de la pista de video del material, en milisegundos (redondeo de cuadros).
const MARGEN_CORTE_MS: u32 = 100;

/// Bytes de disco que se calcula que pide cada segundo del video final: el intermedio casi sin pérdida (x264 crf 12) más el MP4; en el peor caso medido salieron 17,7 MB por segundo.
const BYTES_POR_SEGUNDO: u64 = 20 * 1024 * 1024;
/// Margen fijo de espacio libre, además de la estimación.
const MARGEN_BYTES: u64 = 256 * 1024 * 1024;

/// Estimación de los bytes que necesita montar un video de `duracion_ms`: [`BYTES_POR_SEGUNDO`] por segundo y el margen.
pub(crate) fn espacio_necesario(duracion_ms: u64) -> u64 {
    (duracion_ms / 1000)
        .saturating_mul(BYTES_POR_SEGUNDO)
        .saturating_add(MARGEN_BYTES)
}

/// Lee lo que imprime `df --output=avail -B1`: un encabezado y los bytes libres. `None` si no tiene esa forma.
fn leer_libre(salida: &str) -> Option<u64> {
    salida.lines().last()?.trim().parse().ok()
}

/// Comprueba que la carpeta del destino tenga espacio para montar `duracion_ms` (con `df`, sin crates ni `unsafe`). Si no hay,
/// es [`ErrorPaso::Servicio`] (el espacio puede liberarse, así que se reintenta) y la traza dice cuánto faltaba. Si `df` no
/// responde se sigue (solo se avisa).
async fn comprobar_espacio(carpeta: &Path, duracion_ms: u64) -> Result<(), ErrorPaso> {
    let a_crear = carpeta.to_path_buf();
    bloqueante(move || std::fs::create_dir_all(a_crear)).await?;
    let args = [
        arg("--output=avail"),
        arg("-B1"),
        arg("--"),
        arg(carpeta.as_os_str()),
    ];
    let libre = match ejecutar(Path::new("df"), &args, None, Duration::from_secs(10)).await {
        Ok(salida) if salida.exito => leer_libre(&String::from_utf8_lossy(&salida.stdout)),
        _ => None,
    };
    match libre {
        Some(libre) if libre < espacio_necesario(duracion_ms) => {
            tracing::warn!(
                libre,
                necesario = espacio_necesario(duracion_ms),
                "no hay espacio libre en disco para montar"
            );
            Err(ErrorPaso::Servicio)
        }
        Some(_) => Ok(()),
        None => {
            tracing::warn!("no se pudo medir el espacio libre del disco de montaje");
            Ok(())
        }
    }
}

/// Qué se sabe de cada material que usa el plan: su ruta y si trae audio.
type Preparados = HashMap<Uuid, (PathBuf, bool)>;

/// Sondea cada material del plan una sola vez. Un material que falta, que no está en el disco, que no tiene video o del que
/// un corte se sale (más allá del final de su pista de video) es [`ErrorPaso::Invalido`]: repetir no lo arregla.
async fn preparar_materiales(
    config: &ConfigMontaje,
    plan: &PlanEdicion,
    materiales: &[MaterialParaMontar],
) -> Result<Preparados, ErrorPaso> {
    let mut listos = HashMap::new();
    for id in ids_unicos(plan.cortes()) {
        let material = materiales
            .iter()
            .find(|m| m.id == id)
            .ok_or(ErrorPaso::Invalido("el plan usa un material que no se entregó"))?;
        let ruta = material.ruta.clone();
        let en_disco = ruta.is_absolute() && bloqueante(move || Ok(ruta.is_file())).await?;
        if !en_disco {
            return Err(ErrorPaso::Invalido("un material no está en el disco"));
        }
        let datos = sondear(config, &material.ruta).await?;
        if !datos.con_video {
            return Err(ErrorPaso::Invalido("un material no tiene video"));
        }
        let duracion_video = datos.duracion_video_ms.ok_or(ErrorPaso::Invalido(
            "no se pudo medir la duración del video de un material",
        ))?;
        if plan
            .cortes()
            .iter()
            .any(|c| c.material == id && c.fin_ms > duracion_video.saturating_add(MARGEN_CORTE_MS))
        {
            return Err(ErrorPaso::Invalido("un corte cae fuera del video de su material"));
        }
        listos.insert(id, (material.ruta.clone(), datos.con_audio));
    }
    Ok(listos)
}

/// Cuánto tiempo queda hasta `limite`; si ya pasó, [`ErrorPaso::Tiempo`]. Un solo tope cubre todos los pasos del montaje.
fn restante(limite: Instant) -> Result<Duration, ErrorPaso> {
    limite
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or(ErrorPaso::Tiempo)
}

/// Hace el trabajo dentro de la carpeta temporal: subtítulos, un intermedio por corte, la lista y el paso final (con un
/// segundo intento sin `loudnorm` si el primero falla: el audio en silencio pone NaN en su medición). Deja el resultado en
/// [`ARCHIVO_PARCIAL`].
async fn renderizar(
    config: &ConfigMontaje,
    plan: &PlanEdicion,
    formato: Formato,
    materiales: &[MaterialParaMontar],
    por_id: &Preparados,
    carpeta: &Path,
    limite: Instant,
) -> Result<(), ErrorPaso> {
    let tramos = tramos(plan.cortes());
    let inicios: Vec<u64> = tramos.iter().map(|t| t.inicio_ms).collect();
    let lineas = if plan.con_subtitulos() {
        subtitulos::lineas(plan.cortes(), materiales, &inicios)
    } else {
        Vec::new()
    };
    if !lineas.is_empty() {
        let ass = subtitulos::documento_ass(&lineas, formato, &config.fuente);
        let archivo = carpeta.join(ARCHIVO_SUBTITULOS);
        bloqueante(move || std::fs::write(archivo, ass)).await?;
    }
    let mut con_audio_alguno = false;
    for (i, (corte, tramo)) in plan.cortes().iter().zip(&tramos).enumerate() {
        let (ruta, con_audio) = por_id.get(&corte.material).ok_or(ErrorPaso::Servicio)?;
        con_audio_alguno |= *con_audio;
        let args = argumentos_corte(corte, tramo, ruta, *con_audio, formato, &nombre_intermedio(i));
        if !ejecutar(&config.ffmpeg, &args, Some(carpeta), restante(limite)?)
            .await?
            .exito
        {
            tracing::warn!(corte = i, "FFmpeg no pudo renderizar un corte");
            return Err(ErrorPaso::Servicio);
        }
    }
    let lista = carpeta.join(ARCHIVO_LISTA);
    let texto = lista_concat(tramos.len());
    bloqueante(move || std::fs::write(lista, texto)).await?;
    // Sin ningún audio real no se nivela (loudnorm da NaN sobre silencio puro); con audio, se intenta y si falla se repite sin nivelar.
    let intentos: &[bool] = if con_audio_alguno {
        &[true, false]
    } else {
        &[false]
    };
    for &nivelar in intentos {
        let args = argumentos_final(!lineas.is_empty(), nivelar);
        if ejecutar(&config.ffmpeg, &args, Some(carpeta), restante(limite)?)
            .await?
            .exito
        {
            return Ok(());
        }
        tracing::warn!(nivelar, "FFmpeg no pudo armar el MP4 final");
    }
    Err(ErrorPaso::Servicio)
}

/// Monta `plan` en `destino` (que debe terminar en `.mp4`). Los materiales ilegibles o con un corte fuera de su video son
/// [`ErrorPaso::Invalido`]; un fallo de FFmpeg ya con los materiales sanos es [`ErrorPaso::Servicio`] (se puede reintentar)
/// y pasarse del tiempo total, [`ErrorPaso::Tiempo`]. La carpeta de trabajo se borra siempre.
pub(crate) async fn montar_plan(
    config: &ConfigMontaje,
    plan: &PlanEdicion,
    formato: Formato,
    materiales: &[MaterialParaMontar],
    destino: &Path,
) -> Result<VideoMontado, ErrorPaso> {
    let carpeta = destino
        .parent()
        .ok_or(ErrorPaso::Invalido("el destino no tiene carpeta"))?;
    if destino.extension().and_then(|e| e.to_str()) != Some("mp4") {
        return Err(ErrorPaso::Invalido("el destino debe ser un archivo .mp4"));
    }
    let limite = Instant::now() + config.tiempo_montaje;
    comprobar_espacio(carpeta, plan.duracion_ms()).await?;
    let por_id = preparar_materiales(config, plan, materiales).await?;
    let trabajo = CarpetaTemporal::crear(carpeta, ".montaje").await?;
    let resultado = renderizar(config, plan, formato, materiales, &por_id, trabajo.ruta(), limite).await;
    let resultado = match resultado {
        Ok(()) => {
            let (parcial, final_) = (trabajo.ruta().join(ARCHIVO_PARCIAL), destino.to_path_buf());
            bloqueante(move || std::fs::rename(parcial, final_)).await
        }
        Err(e) => Err(e),
    };
    trabajo.borrar().await;
    resultado.map(|()| VideoMontado {
        ruta: destino.to_path_buf(),
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// La estimación crece con la duración y trae el margen.
    #[test]
    fn estima_el_espacio() {
        assert_eq!(espacio_necesario(0), MARGEN_BYTES);
        assert_eq!(espacio_necesario(60_000), 60 * BYTES_POR_SEGUNDO + MARGEN_BYTES);
        assert_eq!(espacio_necesario(u64::MAX), u64::MAX);
    }

    /// La estimación cubre lo medido en el peor caso (17,7 MB por segundo de video) con margen.
    #[test]
    fn la_estimacion_cubre_el_peor_caso_medido() {
        let por_segundo = espacio_necesario(1000) - MARGEN_BYTES;
        assert!(por_segundo >= 17_700_000, "{por_segundo} bytes por segundo");
    }

    /// Se lee el número que imprime `df` y se rechaza lo que no lo es.
    #[test]
    fn lee_el_espacio_libre() {
        assert_eq!(leer_libre("      Avail\n123456789\n"), Some(123_456_789));
        assert_eq!(leer_libre("Avail\n"), None);
        assert_eq!(leer_libre(""), None);
    }
}
