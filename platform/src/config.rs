//! Configuración del servicio, leída una sola vez de las variables de entorno al arrancar.

use std::net::SocketAddr;
use std::time::Duration;

/// Lo que el servicio necesita para arrancar. Los secretos (la URL de la base) nunca se imprimen.
#[derive(Clone)]
pub struct Config {
    pub direccion: SocketAddr,
    pub url_bd: String,
    /// URL del dueño de las tablas, para correr las migraciones al arrancar. Sin ella no se migra.
    pub url_migraciones: Option<String>,
    pub max_conexiones: u32,
    pub tiempo_pedido: Duration,
}

/// Una variable de entorno que falta o no se puede leer.
#[derive(Debug, thiserror::Error)]
pub enum ErrorConfig {
    #[error("falta la variable de entorno {0}")]
    Falta(&'static str),
    #[error("la variable {0} no es válida: {1}")]
    Invalida(&'static str, String),
}

/// Dirección por defecto: solo esta máquina. Hasta que el login con Keycloak esté listo, el servicio no se expone.
const DIRECCION_POR_DEFECTO: &str = "127.0.0.1:3700";

impl Config {
    /// Lee la configuración con [`Self::leer`]: `DATABASE_URL` es obligatoria; `DATABASE_URL_MIGRACIONES` es opcional;
    /// `CRM_DIRECCION`, `CRM_MAX_CONEXIONES` y `CRM_TIEMPO_PEDIDO_MS` tienen valor por defecto.
    pub fn desde_entorno() -> Result<Self, ErrorConfig> {
        Self::leer(|clave| std::env::var(clave).ok())
    }

    /// Arma la configuración con una función que da cada variable; así se prueba sin tocar el entorno real.
    pub fn leer(var: impl Fn(&str) -> Option<String>) -> Result<Self, ErrorConfig> {
        let url_bd = var("DATABASE_URL").ok_or(ErrorConfig::Falta("DATABASE_URL"))?;
        let direccion = numero_o(&var, "CRM_DIRECCION", DIRECCION_POR_DEFECTO.to_owned())?;
        let max_conexiones = numero_o(&var, "CRM_MAX_CONEXIONES", 10)?;
        let ms: u64 = numero_o(&var, "CRM_TIEMPO_PEDIDO_MS", 10_000)?;
        let direccion = direccion
            .parse()
            .map_err(|_| ErrorConfig::Invalida("CRM_DIRECCION", direccion))?;
        Ok(Self {
            direccion,
            url_bd,
            url_migraciones: var("DATABASE_URL_MIGRACIONES"),
            max_conexiones,
            tiempo_pedido: Duration::from_millis(ms),
        })
    }
}

/// Lee `clave` y la convierte con `FromStr`; si no está, devuelve `por_defecto`.
fn numero_o<T: std::str::FromStr>(
    var: &impl Fn(&str) -> Option<String>,
    clave: &'static str,
    por_defecto: T,
) -> Result<T, ErrorConfig> {
    match var(clave) {
        None => Ok(por_defecto),
        Some(v) => v.parse().map_err(|_| ErrorConfig::Invalida(clave, v)),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn con(pares: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let pares: Vec<(String, String)> = pares.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
        move |k| pares.iter().find(|(c, _)| c == k).map(|(_, v)| v.clone())
    }

    #[test]
    fn sin_url_de_la_base_no_arranca() {
        assert!(matches!(
            Config::leer(con(&[])),
            Err(ErrorConfig::Falta("DATABASE_URL"))
        ));
    }

    #[test]
    fn por_defecto_escucha_solo_en_esta_maquina() {
        let c = Config::leer(con(&[("DATABASE_URL", "postgres://x")])).unwrap();
        assert!(c.direccion.ip().is_loopback());
        assert_eq!(c.max_conexiones, 10);
    }

    #[test]
    fn un_numero_mal_escrito_se_rechaza() {
        let r = Config::leer(con(&[
            ("DATABASE_URL", "postgres://x"),
            ("CRM_MAX_CONEXIONES", "diez"),
        ]));
        assert!(matches!(r, Err(ErrorConfig::Invalida("CRM_MAX_CONEXIONES", _))));
    }
}
