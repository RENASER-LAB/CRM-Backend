//! Monta un plan en un MP4: valida los materiales, arma los subtítulos y llama a FFmpeg con [`super::filtros`]. Escribe en
//! una carpeta temporal junto al destino y solo al terminar bien mueve el archivo (`rename`): nunca queda un MP4 a medias
//! en el destino. Lo llama [`super::MontadorFfmpeg::montar`].

use super::filtros::{ARCHIVO_PARCIAL, ARCHIVO_SUBTITULOS, CorteListo, argumentos, ids_unicos};
use super::proceso::{CarpetaTemporal, bloqueante, ejecutar};
use super::sonda::sondear;
use super::{ConfigMontaje, subtitulos};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use studios_application::ports::outbound::{ErrorPaso, MaterialParaMontar, VideoMontado};
use studios_domain::{Formato, PlanEdicion};
use uuid::Uuid;

/// Qué se sabe de cada material que usa el plan: su ruta y si trae audio.
async fn preparar_materiales(
    config: &ConfigMontaje,
    plan: &PlanEdicion,
    materiales: &[MaterialParaMontar],
) -> Result<HashMap<Uuid, (PathBuf, bool)>, ErrorPaso> {
    let mut listos = HashMap::new();
    for id in ids_unicos(plan.cortes()) {
        let material = materiales
            .iter()
            .find(|m| m.id == id)
            .ok_or(ErrorPaso::Invalido("el plan usa un material que no se entregó"))?;
        if !material.ruta.is_absolute() || !material.ruta.is_file() {
            return Err(ErrorPaso::Invalido("un material no está en el disco"));
        }
        let datos = sondear(config, &material.ruta).await?;
        if !datos.con_video {
            return Err(ErrorPaso::Invalido("un material no tiene video"));
        }
        listos.insert(id, (material.ruta.clone(), datos.con_audio));
    }
    Ok(listos)
}

/// Monta `plan` en `destino` (que debe terminar en `.mp4`). Los materiales ilegibles son [`ErrorPaso::Invalido`]; un fallo
/// de FFmpeg ya con los materiales sanos es [`ErrorPaso::Servicio`] (se puede reintentar) y un tiempo vencido, [`ErrorPaso::Tiempo`].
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
    let por_id = preparar_materiales(config, plan, materiales).await?;
    let trabajo = CarpetaTemporal::crear(carpeta, ".montaje").await?;

    let lineas = if plan.con_subtitulos() {
        subtitulos::lineas(plan.cortes(), materiales)
    } else {
        Vec::new()
    };
    let con_subtitulos = !lineas.is_empty();
    if con_subtitulos {
        let ass = subtitulos::documento_ass(&lineas, formato, &config.fuente);
        let archivo = trabajo.ruta().join(ARCHIVO_SUBTITULOS);
        bloqueante(move || std::fs::write(archivo, ass)).await?;
    }
    let cortes: Vec<CorteListo<'_>> = plan
        .cortes()
        .iter()
        .filter_map(|corte| {
            let (ruta, con_audio) = por_id.get(&corte.material)?;
            Some(CorteListo {
                corte,
                ruta: ruta.clone(),
                con_audio: *con_audio,
            })
        })
        .collect();
    let args = argumentos(&cortes, formato, con_subtitulos);
    let salida = ejecutar(&config.ffmpeg, &args, Some(trabajo.ruta()), config.tiempo_montaje).await?;
    if !salida.exito {
        tracing::warn!("FFmpeg no pudo montar el plan");
        return Err(ErrorPaso::Servicio);
    }
    let (parcial, final_) = (trabajo.ruta().join(ARCHIVO_PARCIAL), destino.to_path_buf());
    bloqueante(move || std::fs::rename(parcial, final_)).await?;
    Ok(VideoMontado {
        ruta: destino.to_path_buf(),
    })
}
