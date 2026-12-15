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
    /// Cada cuánto el trabajo en segundo plano completa los roles base de las empresas que no los tengan.
    pub intervalo_roles_base: Duration,
    pub keycloak: Keycloak,
}

/// Cómo hablar con Keycloak para validar tokens. Las cuatro variables son obligatorias: sin login no se arranca.
#[derive(Clone)]
pub struct Keycloak {
    /// `iss` de los tokens, por ejemplo `http://127.0.0.1:18450/realms/crm`.
    pub emisor: String,
    /// Punto de introspección del realm (RFC 7662).
    pub url_introspeccion: String,
    /// Cliente confidencial del backend en Keycloak.
    pub cliente: String,
    /// Su secreto. Nunca se imprime.
    pub secreto: String,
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
    /// Lee la configuración con [`Self::leer`]: `DATABASE_URL` y las cuatro `KEYCLOAK_*` son obligatorias;
    /// `DATABASE_URL_MIGRACIONES` es opcional; `CRM_DIRECCION`, `CRM_MAX_CONEXIONES`, `CRM_TIEMPO_PEDIDO_MS` y
    /// `CRM_ROLES_BASE_INTERVALO_MS` (60 000 por defecto, al menos 1) tienen valor por defecto.
    pub fn desde_entorno() -> Result<Self, ErrorConfig> {
        Self::leer(|clave| std::env::var(clave).ok())
    }

    /// Arma la configuración con una función que da cada variable; así se prueba sin tocar el entorno real.
    pub fn leer(var: impl Fn(&str) -> Option<String>) -> Result<Self, ErrorConfig> {
        let obligatoria = |clave: &'static str| var(clave).ok_or(ErrorConfig::Falta(clave));
        let url_bd = obligatoria("DATABASE_URL")?;
        let keycloak = Keycloak {
            emisor: obligatoria("KEYCLOAK_EMISOR")?,
            url_introspeccion: obligatoria("KEYCLOAK_INTROSPECCION")?,
            cliente: obligatoria("KEYCLOAK_CLIENTE")?,
            secreto: obligatoria("KEYCLOAK_SECRETO")?,
        };
        let direccion = numero_o(&var, "CRM_DIRECCION", DIRECCION_POR_DEFECTO.to_owned())?;
        let max_conexiones = numero_o(&var, "CRM_MAX_CONEXIONES", 10)?;
        let ms: u64 = numero_o(&var, "CRM_TIEMPO_PEDIDO_MS", 10_000)?;
        let intervalo_ms: u64 = numero_o(&var, "CRM_ROLES_BASE_INTERVALO_MS", 60_000)?;
        if intervalo_ms == 0 {
            return Err(ErrorConfig::Invalida("CRM_ROLES_BASE_INTERVALO_MS", "0".into()));
        }
        let direccion = direccion
            .parse()
            .map_err(|_| ErrorConfig::Invalida("CRM_DIRECCION", direccion))?;
        Ok(Self {
            direccion,
            url_bd,
            url_migraciones: var("DATABASE_URL_MIGRACIONES"),
            max_conexiones,
            tiempo_pedido: Duration::from_millis(ms),
            intervalo_roles_base: Duration::from_millis(intervalo_ms),
            keycloak,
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

    /// Las variables obligatorias más `pares`, que pueden pisarlas; un valor vacío quita la variable.
    fn con(pares: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + use<> {
        let mut vars: std::collections::HashMap<String, String> = [
            ("DATABASE_URL", "postgres://x"),
            ("KEYCLOAK_EMISOR", "http://kc/realms/crm"),
            (
                "KEYCLOAK_INTROSPECCION",
                "http://kc/realms/crm/protocol/openid-connect/token/introspect",
            ),
            ("KEYCLOAK_CLIENTE", "crm-backend"),
            ("KEYCLOAK_SECRETO", "secreto"),
        ]
        .iter()
        .map(|(k, v)| ((*k).into(), (*v).into()))
        .collect();
        for (k, v) in pares {
            if v.is_empty() {
                vars.remove(*k);
            } else {
                vars.insert((*k).into(), (*v).into());
            }
        }
        move |k| vars.get(k).cloned()
    }

    #[test]
    fn sin_url_de_la_base_no_arranca() {
        assert!(matches!(
            Config::leer(con(&[("DATABASE_URL", "")])),
            Err(ErrorConfig::Falta("DATABASE_URL"))
        ));
    }

    #[test]
    fn sin_keycloak_no_arranca() {
        assert!(matches!(
            Config::leer(con(&[("KEYCLOAK_SECRETO", "")])),
            Err(ErrorConfig::Falta("KEYCLOAK_SECRETO"))
        ));
    }

    #[test]
    fn por_defecto_escucha_solo_en_esta_maquina() {
        let c = Config::leer(con(&[])).unwrap();
        assert!(c.direccion.ip().is_loopback());
        assert_eq!(c.max_conexiones, 10);
    }

    #[test]
    fn el_intervalo_de_los_roles_base_es_de_60_s_y_se_puede_cambiar_pero_no_a_cero() {
        assert_eq!(
            Config::leer(con(&[])).unwrap().intervalo_roles_base,
            Duration::from_secs(60)
        );
        let c = Config::leer(con(&[("CRM_ROLES_BASE_INTERVALO_MS", "250")])).unwrap();
        assert_eq!(c.intervalo_roles_base, Duration::from_millis(250));
        let cero = Config::leer(con(&[("CRM_ROLES_BASE_INTERVALO_MS", "0")]));
        assert!(matches!(
            cero,
            Err(ErrorConfig::Invalida("CRM_ROLES_BASE_INTERVALO_MS", _))
        ));
    }

    #[test]
    fn un_numero_mal_escrito_se_rechaza() {
        let r = Config::leer(con(&[("CRM_MAX_CONEXIONES", "diez")]));
        assert!(matches!(r, Err(ErrorConfig::Invalida("CRM_MAX_CONEXIONES", _))));
    }
}
