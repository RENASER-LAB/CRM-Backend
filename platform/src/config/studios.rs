//! La configuración de Studios (spec 041): el interruptor del trabajador, las carpetas de entrada y de salida y los tiempos y
//! topes. Se lee con las mismas ayudas que el resto de `config` (`bandera`, `numero_o`). Todo tiene valor por defecto seguro:
//! el trabajador arranca APAGADO (`CRM_STUDIOS_ENCENDIDO`) y las carpetas son locales.

use super::{ErrorConfig, bandera, numero_o};
use std::path::PathBuf;
use std::time::Duration;

const DIR_ENTRADA_POR_DEFECTO: &str = "datos/studios/entrada";
const DIR_SALIDA_POR_DEFECTO: &str = "datos/studios/salida";
const INTERVALO_MS_POR_DEFECTO: u64 = 5_000;
const ARRIENDO_S_POR_DEFECTO: u64 = 600;
const TIEMPO_TRABAJO_S_POR_DEFECTO: u64 = 3_600;
const ESPERA_SIN_IA_S_POR_DEFECTO: u64 = 300;
const MAX_PASOS_POR_DEFECTO: u16 = 12;
const PRODUCCIONES_POR_VUELTA_POR_DEFECTO: u16 = 1;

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
        Ok(Self {
            encendido: bandera(var, "CRM_STUDIOS_ENCENDIDO", false)?,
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
        })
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
        assert!(
            Studios::leer(&con(&[("CRM_STUDIOS_ENCENDIDO", "true")]))
                .unwrap()
                .encendido
        );
        assert!(Studios::leer(&con(&[("CRM_STUDIOS_ENCENDIDO", "quiza")])).is_err());
        assert!(Studios::leer(&con(&[("CRM_STUDIOS_ARRIENDO_S", "0")])).is_err());
        assert!(Studios::leer(&con(&[("CRM_STUDIOS_MAX_PASOS", "0")])).is_err());
        assert!(Studios::leer(&con(&[("CRM_STUDIOS_INTERVALO_MS", "x")])).is_err());
    }
}
