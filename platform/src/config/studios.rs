//! La configuración de Studios (spec 041): el interruptor del trabajador, las carpetas de entrada y de salida y los tiempos y
//! topes. Se lee con las mismas ayudas que el resto de `config` (`bandera`, `numero_o`). Todo tiene valor por defecto seguro:
//! el trabajador arranca APAGADO (`CRM_STUDIOS_ENCENDIDO`) y las carpetas son locales.

use super::{ErrorConfig, bandera, numero_o};
use std::path::PathBuf;
use std::time::Duration;

const DIR_ENTRADA_POR_DEFECTO: &str = "datos/studios/entrada";
const DIR_SALIDA_POR_DEFECTO: &str = "datos/studios/salida";
const INTERVALO_MS_POR_DEFECTO: u64 = 5_000;
const ARRIENDO_S_POR_DEFECTO: u64 = 1_800;
const TIEMPO_TRABAJO_S_POR_DEFECTO: u64 = 3_600;
const ESPERA_SIN_IA_S_POR_DEFECTO: u64 = 300;
const MAX_PASOS_POR_DEFECTO: u16 = 12;
/// Lo más que se acepta de cualquier tiempo en segundos: 7 días.
const MAX_SEGUNDOS: u64 = 7 * 86_400;
const PRODUCCIONES_POR_VUELTA_POR_DEFECTO: u16 = 1;
const DIR_TRABAJO_POR_DEFECTO: &str = "datos/studios/trabajo";
const FUENTE_POR_DEFECTO: &str = "Noto Sans";
const TIEMPO_MEDIR_S_POR_DEFECTO: u64 = 300;
const TIEMPO_MONTAJE_S_POR_DEFECTO: u64 = 900;
const TIEMPO_WHISPER_S_POR_DEFECTO: u64 = 900;
const MONTAJES_A_LA_VEZ_POR_DEFECTO: usize = 1;

/// Studios: producciones de video por marca. Con `encendido = false` (por defecto) el servicio acepta pedidos y quedan en la
/// cola; no se transcribe, planea ni monta nada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Studios {
    /// Si el trabajador toma producciones de la cola.
    pub encendido: bool,
    /// Carpeta de entrada: de aquí salen los materiales, siempre por ruta relativa.
    pub dir_entrada: PathBuf,
    /// Carpeta de salida: aquí quedan los MP4 montados.
    pub dir_salida: PathBuf,
    /// Descanso del trabajador cuando la cola quedó sin producciones; al menos 1 ms.
    pub intervalo: Duration,
    /// Cuánto dura el arriendo de una producción tomada; al menos 1 s.
    pub arriendo: Duration,
    /// Tiempo máximo de una producción desde que empieza; al menos 1 s.
    pub tiempo_trabajo: Duration,
    /// Cuánto espera una producción sin cupo de IA antes de volver a la cola; al menos 1 s.
    pub espera_sin_ia: Duration,
    /// Pasos máximos de una producción; al menos 1.
    pub max_pasos: u16,
    /// Producciones que toma el trabajador seguidas antes de descansar; al menos 1.
    pub producciones_por_vuelta: u16,
    /// FFmpeg y ffprobe (ruta o nombre en el PATH) y la fuente de los subtítulos.
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub fuente: String,
    /// Tiempo máximo de medir o controlar un video y de un montaje; montajes que corren a la vez (al menos 1).
    pub tiempo_medir: Duration,
    pub tiempo_montaje: Duration,
    pub montajes_a_la_vez: usize,
    /// Whisper: el intérprete y el script (obligatorios solo con Studios encendido), la carpeta de trabajo y el tiempo máximo.
    pub whisper_interprete: Option<PathBuf>,
    pub whisper_script: Option<PathBuf>,
    pub dir_trabajo: PathBuf,
    pub tiempo_whisper: Duration,
}

impl Default for Studios {
    /// Los valores por defecto: apagado, carpetas locales y los tiempos y topes de las constantes de este archivo.
    fn default() -> Self {
        Self {
            encendido: false,
            dir_entrada: PathBuf::from(DIR_ENTRADA_POR_DEFECTO),
            dir_salida: PathBuf::from(DIR_SALIDA_POR_DEFECTO),
            intervalo: Duration::from_millis(INTERVALO_MS_POR_DEFECTO),
            arriendo: Duration::from_secs(ARRIENDO_S_POR_DEFECTO),
            tiempo_trabajo: Duration::from_secs(TIEMPO_TRABAJO_S_POR_DEFECTO),
            espera_sin_ia: Duration::from_secs(ESPERA_SIN_IA_S_POR_DEFECTO),
            max_pasos: MAX_PASOS_POR_DEFECTO,
            producciones_por_vuelta: PRODUCCIONES_POR_VUELTA_POR_DEFECTO,
            ffmpeg: PathBuf::from("ffmpeg"),
            ffprobe: PathBuf::from("ffprobe"),
            fuente: FUENTE_POR_DEFECTO.to_owned(),
            tiempo_medir: Duration::from_secs(TIEMPO_MEDIR_S_POR_DEFECTO),
            tiempo_montaje: Duration::from_secs(TIEMPO_MONTAJE_S_POR_DEFECTO),
            montajes_a_la_vez: MONTAJES_A_LA_VEZ_POR_DEFECTO,
            whisper_interprete: None,
            whisper_script: None,
            dir_trabajo: PathBuf::from(DIR_TRABAJO_POR_DEFECTO),
            tiempo_whisper: Duration::from_secs(TIEMPO_WHISPER_S_POR_DEFECTO),
        }
    }
}

impl Studios {
    /// Lee las variables `CRM_STUDIOS_*`; rechaza ceros donde no sirven y un arriendo que no cubre el tiempo máximo de un
    /// paso largo (el arriendo se renueva en cada paso guardado, pero un paso no puede durar más que el arriendo).
    pub(super) fn leer(var: &impl Fn(&str) -> Option<String>) -> Result<Self, ErrorConfig> {
        let segundos = |clave: &'static str, por_defecto: u64| -> Result<Duration, ErrorConfig> {
            let s: u64 = numero_o(var, clave, por_defecto)?;
            if s == 0 {
                return Err(ErrorConfig::Invalida(clave, "0".into()));
            }
            // Un tope razonable (7 días): un valor enorme desbordaría las fechas del arriendo y de la espera.
            if s > MAX_SEGUNDOS {
                return Err(ErrorConfig::Invalida(
                    clave,
                    format!("{s} pasa de {MAX_SEGUNDOS} segundos (7 días)"),
                ));
            }
            Ok(Duration::from_secs(s))
        };
        let intervalo_ms: u64 = numero_o(var, "CRM_STUDIOS_INTERVALO_MS", INTERVALO_MS_POR_DEFECTO)?;
        let max_pasos: u16 = numero_o(var, "CRM_STUDIOS_MAX_PASOS", MAX_PASOS_POR_DEFECTO)?;
        let por_vuelta: u16 = numero_o(
            var,
            "CRM_STUDIOS_PRODUCCIONES_POR_VUELTA",
            PRODUCCIONES_POR_VUELTA_POR_DEFECTO,
        )?;
        for (clave, es_cero) in [
            ("CRM_STUDIOS_INTERVALO_MS", intervalo_ms == 0),
            ("CRM_STUDIOS_MAX_PASOS", max_pasos == 0),
            ("CRM_STUDIOS_PRODUCCIONES_POR_VUELTA", por_vuelta == 0),
        ] {
            if es_cero {
                return Err(ErrorConfig::Invalida(clave, "0".into()));
            }
        }
        let montajes_a_la_vez: usize = numero_o(
            var,
            "CRM_STUDIOS_MONTAJES_A_LA_VEZ",
            MONTAJES_A_LA_VEZ_POR_DEFECTO,
        )?;
        if montajes_a_la_vez == 0 {
            return Err(ErrorConfig::Invalida("CRM_STUDIOS_MONTAJES_A_LA_VEZ", "0".into()));
        }
        let encendido = bandera(var, "CRM_STUDIOS_ENCENDIDO", false)?;
        let ruta = |clave: &'static str| var(clave).filter(|v| !v.trim().is_empty()).map(PathBuf::from);
        let (whisper_interprete, whisper_script) = (
            ruta("CRM_STUDIOS_WHISPER_PYTHON"),
            ruta("CRM_STUDIOS_WHISPER_SCRIPT"),
        );
        if encendido && whisper_interprete.is_none() {
            return Err(ErrorConfig::Falta("CRM_STUDIOS_WHISPER_PYTHON"));
        }
        if encendido && whisper_script.is_none() {
            return Err(ErrorConfig::Falta("CRM_STUDIOS_WHISPER_SCRIPT"));
        }
        let estudios = Self {
            encendido,
            dir_entrada: numero_o(
                var,
                "CRM_STUDIOS_DIR_ENTRADA",
                PathBuf::from(DIR_ENTRADA_POR_DEFECTO),
            )?,
            dir_salida: numero_o(
                var,
                "CRM_STUDIOS_DIR_SALIDA",
                PathBuf::from(DIR_SALIDA_POR_DEFECTO),
            )?,
            intervalo: Duration::from_millis(intervalo_ms),
            arriendo: segundos("CRM_STUDIOS_ARRIENDO_S", ARRIENDO_S_POR_DEFECTO)?,
            tiempo_trabajo: segundos("CRM_STUDIOS_TIEMPO_TRABAJO_S", TIEMPO_TRABAJO_S_POR_DEFECTO)?,
            espera_sin_ia: segundos("CRM_STUDIOS_ESPERA_SIN_IA_S", ESPERA_SIN_IA_S_POR_DEFECTO)?,
            max_pasos,
            producciones_por_vuelta: por_vuelta,
            ffmpeg: numero_o(var, "CRM_STUDIOS_FFMPEG", PathBuf::from("ffmpeg"))?,
            ffprobe: numero_o(var, "CRM_STUDIOS_FFPROBE", PathBuf::from("ffprobe"))?,
            fuente: numero_o(var, "CRM_STUDIOS_FUENTE", FUENTE_POR_DEFECTO.to_owned())?,
            tiempo_medir: segundos("CRM_STUDIOS_TIEMPO_MEDIR_S", TIEMPO_MEDIR_S_POR_DEFECTO)?,
            tiempo_montaje: segundos("CRM_STUDIOS_TIEMPO_MONTAJE_S", TIEMPO_MONTAJE_S_POR_DEFECTO)?,
            montajes_a_la_vez,
            whisper_interprete,
            whisper_script,
            dir_trabajo: numero_o(
                var,
                "CRM_STUDIOS_DIR_TRABAJO",
                PathBuf::from(DIR_TRABAJO_POR_DEFECTO),
            )?,
            tiempo_whisper: segundos("CRM_STUDIOS_TIEMPO_WHISPER_S", TIEMPO_WHISPER_S_POR_DEFECTO)?,
        };
        estudios.arriendo_cubre_los_pasos()?;
        Ok(estudios)
    }

    /// El paso más largo que corre sin guardar avance: transcribir un video, montar o medir. El arriendo de la cola tiene que
    /// cubrirlo (el avance renueva el arriendo entre pasos); un arriendo menor haría que otro trabajador retome una producción
    /// viva. El paso de la IA lo suma `apps/api`, que conoce el tiempo de texto del agente.
    pub fn paso_mas_largo(&self) -> Duration {
        self.tiempo_whisper
            .max(self.tiempo_montaje)
            .max(self.tiempo_medir)
    }

    /// Falla si el arriendo no cubre el paso más largo (con un margen de un minuto) o si el tiempo de trabajo no lo alcanza.
    fn arriendo_cubre_los_pasos(&self) -> Result<(), ErrorConfig> {
        let minimo = self.paso_mas_largo() + Duration::from_secs(60);
        if self.arriendo < minimo {
            return Err(ErrorConfig::Invalida(
                "CRM_STUDIOS_ARRIENDO_S",
                format!(
                    "{} s no cubre el paso más largo ({} s) más un minuto",
                    self.arriendo.as_secs(),
                    self.paso_mas_largo().as_secs()
                ),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Variables con `pares`.
    fn con(pares: &[(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> + use<> {
        let v: Vec<(&'static str, &'static str)> = pares.to_vec();
        move |c: &str| v.iter().find(|(k, _)| *k == c).map(|(_, x)| (*x).to_owned())
    }

    #[test]
    fn studios_arranca_apagado_con_carpetas_locales() {
        let s = Studios::leer(&con(&[])).unwrap();
        assert_eq!(s, Studios::default());
        assert!(!s.encendido);
        assert_eq!(s.dir_entrada, PathBuf::from("datos/studios/entrada"));
        assert_eq!(s.max_pasos, 12);
    }

    #[test]
    fn studios_se_enciende_con_la_variable_y_rechaza_ceros_y_basura() {
        let encendido = [
            ("CRM_STUDIOS_ENCENDIDO", "true"),
            ("CRM_STUDIOS_WHISPER_PYTHON", "/usr/bin/python3"),
            ("CRM_STUDIOS_WHISPER_SCRIPT", "words.py"),
        ];
        assert!(Studios::leer(&con(&encendido)).unwrap().encendido);
        // Encendido sin Whisper no arranca y dice cuál variable falta.
        assert!(matches!(
            Studios::leer(&con(&[("CRM_STUDIOS_ENCENDIDO", "true")])),
            Err(ErrorConfig::Falta("CRM_STUDIOS_WHISPER_PYTHON"))
        ));
        assert!(matches!(
            Studios::leer(&con(&[
                ("CRM_STUDIOS_ENCENDIDO", "true"),
                ("CRM_STUDIOS_WHISPER_PYTHON", "/usr/bin/python3")
            ])),
            Err(ErrorConfig::Falta("CRM_STUDIOS_WHISPER_SCRIPT"))
        ));
        assert!(
            Studios::leer(&con(&[("CRM_STUDIOS_ARRIENDO_S", "100")])).is_err(),
            "el arriendo no cubre montar"
        );
        assert!(Studios::leer(&con(&[("CRM_STUDIOS_ENCENDIDO", "quiza")])).is_err());
        assert!(Studios::leer(&con(&[("CRM_STUDIOS_ARRIENDO_S", "0")])).is_err());
        assert!(Studios::leer(&con(&[("CRM_STUDIOS_MAX_PASOS", "0")])).is_err());
        // Un tiempo enorme se rechaza al arrancar: desbordaría las fechas del arriendo y de la espera.
        for clave in [
            "CRM_STUDIOS_ESPERA_SIN_IA_S",
            "CRM_STUDIOS_ARRIENDO_S",
            "CRM_STUDIOS_TIEMPO_TRABAJO_S",
        ] {
            assert!(
                Studios::leer(&con(&[(clave, "18446744073709551615")])).is_err(),
                "{clave}"
            );
            assert!(Studios::leer(&con(&[(clave, "604801")])).is_err(), "{clave}");
        }
        assert!(Studios::leer(&con(&[("CRM_STUDIOS_INTERVALO_MS", "x")])).is_err());
    }
}
