//! Montaje de videos con FFmpeg 8 y ffprobe (spec 041, R8): [`MontadorFfmpeg`] implementa el puerto [`Montador`]. Mide y da
//! la huella ([`sonda`]), monta el plan ([`montar`], con [`filtros`] y [`subtitulos`]) y controla el MP4 ([`calidad`]).
//! Los programas se lanzan con [`proceso`]: argumentos sueltos, tiempo máximo y muerte al cancelar. `apps/api` lo construye
//! con [`ConfigMontaje`] y lo entrega al procesador de producciones.

mod calidad;
mod filtros;
mod montar;
pub(crate) mod proceso;
pub(crate) mod sonda;
mod subtitulos;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use studios_application::ports::outbound::{
    ControlCalidad, ErrorPaso, MaterialParaMontar, Montador, VideoMontado,
};
use studios_domain::{Formato, PlanEdicion};
use tokio::sync::Semaphore;

/// Lectores de FFmpeg que se aceptan para un material: MP4 y MOV, Matroska y WebM, y AVI. Cualquier otro formato (listas de
/// reproducción, guiones de unión) se rechaza al abrir el archivo.
pub(crate) const FORMATOS_PERMITIDOS: &str = "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi";

/// Cómo se ejecuta el montaje. Lo arma `apps/api` desde su configuración.
#[derive(Debug, Clone)]
pub struct ConfigMontaje {
    /// Programa FFmpeg (ruta o nombre en el PATH).
    pub ffmpeg: PathBuf,
    /// Programa ffprobe (ruta o nombre en el PATH).
    pub ffprobe: PathBuf,
    /// Nombre de la fuente de los subtítulos; si no está instalada, libass usa otra.
    pub fuente: String,
    /// Tiempo máximo de una medición, una huella o un control.
    pub tiempo_medir: Duration,
    /// Tiempo máximo de un montaje.
    pub tiempo_montaje: Duration,
    /// Montajes que pueden correr a la vez en este servicio (mínimo 1).
    pub montajes_a_la_vez: usize,
}

impl Default for ConfigMontaje {
    /// `ffmpeg` y `ffprobe` del PATH, fuente «Noto Sans», 5 minutos para medir, 15 para montar y un montaje a la vez.
    fn default() -> Self {
        Self {
            ffmpeg: PathBuf::from("ffmpeg"),
            ffprobe: PathBuf::from("ffprobe"),
            fuente: "Noto Sans".to_owned(),
            tiempo_medir: Duration::from_secs(300),
            tiempo_montaje: Duration::from_secs(900),
            montajes_a_la_vez: 1,
        }
    }
}

/// El montador sobre FFmpeg. Se clona barato: comparte el semáforo que limita los montajes simultáneos (ARCH-07).
#[derive(Debug, Clone)]
pub struct MontadorFfmpeg {
    config: Arc<ConfigMontaje>,
    turno: Arc<Semaphore>,
}

impl MontadorFfmpeg {
    /// Crea el montador con su configuración y su semáforo.
    pub fn nuevo(config: ConfigMontaje) -> Self {
        let turnos = config.montajes_a_la_vez.max(1);
        Self {
            config: Arc::new(config),
            turno: Arc::new(Semaphore::new(turnos)),
        }
    }

    /// Lo que hace [`Montador::medir`] sin su plazo global: sondea el video, comprueba que lo sea y calcula su huella.
    async fn medir_sin_plazo(&self, video: &Path) -> Result<(String, u32), ErrorPaso> {
        let datos = sonda::sondear(&self.config, video).await?;
        if !datos.con_video {
            return Err(ErrorPaso::Invalido("el archivo no tiene video"));
        }
        Ok((
            sonda::huella(&self.config, video).await?,
            datos
                .duracion_video_ms
                .ok_or(ErrorPaso::Invalido("no se pudo medir la duración del video"))?,
        ))
    }
}

impl Montador for MontadorFfmpeg {
    /// Huella SHA-256 de los bytes del archivo y duración de su pista de video (de la pista, de su etiqueta `DURATION` o contando cuadros), con
    /// [`sonda::huella`] y [`sonda::sondear`]. Sin video, es inválido. Todo `medir` comparte UN solo plazo, `tiempo_medir` (aunque
    /// lance hasta tres programas, juntos no pasan de él, y un pedido HTTP que mide un video no espera más): vencido, es
    /// [`ErrorPaso::Tiempo`].
    async fn medir(&self, video: &Path) -> Result<(String, u32), ErrorPaso> {
        tokio::time::timeout(self.config.tiempo_medir, self.medir_sin_plazo(video))
            .await
            .unwrap_or(Err(ErrorPaso::Tiempo))
    }

    /// Monta el plan con [`montar::montar_plan`], un montaje a la vez por turno del semáforo.
    async fn montar(
        &self,
        plan: &PlanEdicion,
        formato: Formato,
        materiales: &[MaterialParaMontar],
        destino: &Path,
    ) -> Result<VideoMontado, ErrorPaso> {
        let _turno = self.turno.acquire().await.map_err(|_| ErrorPaso::Servicio)?;
        montar::montar_plan(&self.config, plan, formato, materiales, destino).await
    }

    /// Comprueba el MP4 contra el plan y el formato con [`calidad::controlar_video`].
    async fn controlar(
        &self,
        video: &VideoMontado,
        plan: &PlanEdicion,
        formato: Formato,
    ) -> Result<ControlCalidad, ErrorPaso> {
        calidad::controlar_video(&self.config, &video.ruta, plan, formato).await
    }
}
