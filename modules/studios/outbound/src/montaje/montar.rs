//! Monta un plan en un MP4: valida los materiales, renderiza cada corte a un intermedio exacto (un decodificador a la vez),
//! los une, nivela el audio, quema los subtítulos y codifica el MP4 final con [`super::filtros`]. Trabaja en una carpeta
//! temporal junto al destino y solo al terminar bien mueve el archivo (`rename`): nunca queda un MP4 a medias en el destino.
//! Lo llama [`super::MontadorFfmpeg::montar`].

use super::filtros::{
    ARCHIVO_LISTA, ARCHIVO_PARCIAL, ARCHIVO_SUBTITULOS, argumentos_corte, argumentos_final, ids_unicos,
    lista_concat, nombre_intermedio, tramos,
};
use super::proceso::{CarpetaTemporal, bloqueante, ejecutar};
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
        let Some(duracion_video) = datos
            .duracion_video_ms
            .or(datos.con_video.then_some(datos.duracion_ms))
        else {
            return Err(ErrorPaso::Invalido("un material no tiene video"));
        };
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
