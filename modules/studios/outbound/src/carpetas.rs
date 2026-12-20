//! Los archivos de Studios en el disco: la carpeta de entrada (material) y la de salida (videos montados). Toda ruta se resuelve
//! con `canonicalize` (sin enlaces simbólicos ni `..`) y debe seguir dentro de su raíz (041-R4). El disco se toca con
//! `spawn_blocking` (ARCH-07). Implementa [`Carpetas`]; lo usan registrar material, el procesador y la descarga del video.

use kernel::{EmpresaId, ErrorAlmacen};
use std::path::{Component, Path, PathBuf};
use studios_application::ports::outbound::{Carpetas, ErrorRuta};
use studios_domain::RutaRelativa;
use uuid::Uuid;

/// Tope de un video para descargarlo entero en memoria: 1 GiB.
const MAX_VIDEO_BYTES: u64 = 1 << 30;

/// Las carpetas de entrada y de salida configuradas (`CRM_STUDIOS_ENTRADA` y `CRM_STUDIOS_SALIDA` en `apps/api`).
#[derive(Debug, Clone)]
pub struct CarpetasDisco {
    entrada: PathBuf,
    salida: PathBuf,
}

impl CarpetasDisco {
    /// Guarda las dos raíces; no las crea ni las comprueba hasta que se usan.
    pub fn nuevo(entrada: PathBuf, salida: PathBuf) -> Self {
        Self { entrada, salida }
    }
}

/// ¿La ruta relativa solo tiene partes normales (sin `..`, `.`, raíz ni letra de unidad)?
fn solo_partes_normales(relativa: &str) -> bool {
    !relativa.is_empty() && Path::new(relativa).components().all(|c| matches!(c, Component::Normal(_)))
}

/// Resuelve `relativa` dentro de `raiz` y devuelve la ruta real si es un archivo que sigue dentro de ella (sin seguir un
/// enlace simbólico hacia fuera). Es bloqueante: se llama dentro de `spawn_blocking`.
fn resolver(raiz: &Path, relativa: &str, tope: Option<u64>) -> Result<PathBuf, ErrorRuta> {
    if !solo_partes_normales(relativa) {
        return Err(ErrorRuta::Fuera);
    }
    let raiz = raiz.canonicalize().map_err(|_| ErrorRuta::Fuera)?;
    let real = raiz.join(relativa).canonicalize().map_err(|_| ErrorRuta::Fuera)?;
    let meta = std::fs::metadata(&real).map_err(|_| ErrorRuta::Fuera)?;
    if !real.starts_with(&raiz) || !meta.is_file() || tope.is_some_and(|t| meta.len() > t) {
        return Err(ErrorRuta::Fuera);
    }
    Ok(real)
}

/// Ejecuta el trabajo de disco fuera del runtime; un hilo caído es un error del almacén.
async fn en_hilo<T: Send + 'static>(
    trabajo: impl FnOnce() -> Result<T, ErrorRuta> + Send + 'static,
) -> Result<T, ErrorRuta> {
    tokio::task::spawn_blocking(trabajo)
        .await
        .map_err(|_| ErrorRuta::Almacen(ErrorAlmacen::Interno("falló una tarea de disco".into())))?
}

impl Carpetas for CarpetasDisco {
    /// El material de la carpeta de entrada, ya comprobado con [`resolver`].
    async fn material(&self, ruta: &RutaRelativa) -> Result<PathBuf, ErrorRuta> {
        let (raiz, relativa) = (self.entrada.clone(), ruta.como_texto().to_owned());
        en_hilo(move || resolver(&raiz, &relativa, None)).await
    }

    /// `<salida>/<empresa>/<produccion>/<numero>.mp4` y su forma relativa. Crea la carpeta de la producción (el archivo no
    /// existe aún) para que el montador solo escriba; si no puede, el montador fallará y la producción lo dirá.
    fn destino(&self, empresa: EmpresaId, produccion: Uuid, intento: u16) -> (PathBuf, String) {
        let relativa = format!("{}/{produccion}/{intento}.mp4", empresa.valor());
        let ruta = self.salida.join(&relativa);
        if let Some(carpeta) = ruta.parent()
            && let Err(e) = std::fs::create_dir_all(carpeta)
        {
            tracing::warn!(error = %e.kind(), "no se pudo crear la carpeta de salida");
        }
        (ruta, relativa)
    }

    /// Lee un video por su ruta relativa a la salida, con [`resolver`] y el tope de tamaño [`MAX_VIDEO_BYTES`].
    async fn leer_video(&self, relativa: &str) -> Result<Vec<u8>, ErrorRuta> {
        let (raiz, relativa) = (self.salida.clone(), relativa.to_owned());
        en_hilo(move || {
            let real = resolver(&raiz, &relativa, Some(MAX_VIDEO_BYTES))?;
            std::fs::read(real).map_err(|_| ErrorRuta::Fuera)
        })
        .await
    }
}
