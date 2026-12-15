//! Configuración del servicio, leída una sola vez de las variables de entorno al arrancar.

use axum::http::HeaderValue;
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
    /// Orígenes del navegador que pueden llamar a la API (CORS), por ejemplo el frontend en `http://localhost:3000`.
    /// Vacío: ningún navegador de otro origen puede (se niega por defecto).
    pub origenes_cors: Vec<HeaderValue>,
    pub smtp: Smtp,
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

/// Cómo mandar correo (spec 010). Son textos tal como vienen del entorno: los valida el módulo de notificaciones al
/// arrancar (modo, host de loopback en el modo local, credenciales). La clave nunca se imprime, tampoco con `{:?}`.
#[derive(Clone)]
pub struct Smtp {
    /// `local` (Mailpit, sin TLS), `tls-implicito` o `starttls`.
    pub modo: String,
    pub host: String,
    /// Sin valor, el de cada modo (1025, 465 o 587).
    pub puerto: Option<u16>,
    pub usuario: Option<String>,
    /// Nunca se imprime.
    pub clave: Option<String>,
    /// Quién firma los correos, por ejemplo `CRM Renaser <crm@renaser.pe>`.
    pub remitente: String,
}

impl std::fmt::Debug for Smtp {
    /// Muestra la configuración sin usuario ni clave.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Smtp")
            .field("modo", &self.modo)
            .field("host", &self.host)
            .field("puerto", &self.puerto)
            .field("credenciales", &self.usuario.as_ref().map(|_| "***"))
            .field("remitente", &self.remitente)
            .finish()
    }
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
    /// Lee la configuración con [`Self::leer`]: `DATABASE_URL`, las cuatro `KEYCLOAK_*` y `CRM_SMTP_MODO`, `CRM_SMTP_HOST`
    /// y `CRM_SMTP_REMITENTE` son obligatorias; `DATABASE_URL_MIGRACIONES`, `CRM_SMTP_PUERTO`, `CRM_SMTP_USUARIO` y
    /// `CRM_SMTP_CLAVE` son opcionales; `CRM_DIRECCION`, `CRM_MAX_CONEXIONES`, `CRM_TIEMPO_PEDIDO_MS` y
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
        let smtp = Smtp {
            modo: obligatoria("CRM_SMTP_MODO")?,
            host: obligatoria("CRM_SMTP_HOST")?,
            puerto: match var("CRM_SMTP_PUERTO") {
                None => None,
                Some(p) => Some(
                    p.parse()
                        .map_err(|_| ErrorConfig::Invalida("CRM_SMTP_PUERTO", p))?,
                ),
            },
            usuario: var("CRM_SMTP_USUARIO"),
            clave: var("CRM_SMTP_CLAVE"),
            remitente: obligatoria("CRM_SMTP_REMITENTE")?,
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
            origenes_cors: origenes_cors(var("CRM_ORIGENES_CORS"))?,
            smtp,
        })
    }
}

/// Lee `CRM_ORIGENES_CORS`, separados por comas. Cada uno tiene que ser `http://` o `https://` y nunca `*`: con login,
/// abrir la API a cualquier origen no es aceptable. Sin la variable, la lista queda vacía.
fn origenes_cors(valor: Option<String>) -> Result<Vec<HeaderValue>, ErrorConfig> {
    let invalido = |o: &str| ErrorConfig::Invalida("CRM_ORIGENES_CORS", o.to_owned());
    valor
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|o| !o.is_empty())
        .map(|o| {
            // Solo «esquema://host[:puerto]», como llega en la cabecera Origin: con ruta, barra o comodín nunca
            // coincidiría, y es mejor que el error de tipeo falle al arrancar.
            let host = o.strip_prefix("https://").or_else(|| o.strip_prefix("http://"));
            let valido = host.is_some_and(|h| !h.is_empty() && !h.contains(['/', '*', '?', '#']));
            if !valido {
                return Err(invalido(o));
            }
            HeaderValue::from_str(o).map_err(|_| invalido(o))
        })
        .collect()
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
            ("CRM_SMTP_MODO", "local"),
            ("CRM_SMTP_HOST", "127.0.0.1"),
            ("CRM_SMTP_REMITENTE", "CRM Renaser <crm@renaser.pe>"),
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
    fn sin_la_configuracion_de_correo_no_arranca() {
        for faltante in ["CRM_SMTP_MODO", "CRM_SMTP_HOST", "CRM_SMTP_REMITENTE"] {
            assert!(
                matches!(Config::leer(con(&[(faltante, "")])), Err(ErrorConfig::Falta(f)) if f == faltante),
                "{faltante}"
            );
        }
    }

    #[test]
    fn el_correo_trae_sus_valores_y_el_puerto_es_opcional() {
        let c = Config::leer(con(&[])).unwrap();
        assert_eq!(
            (c.smtp.modo.as_str(), c.smtp.puerto, c.smtp.usuario),
            ("local", None, None)
        );
        let c = Config::leer(con(&[("CRM_SMTP_PUERTO", "2525"), ("CRM_SMTP_USUARIO", "crm")])).unwrap();
        assert_eq!(
            (c.smtp.puerto, c.smtp.usuario.as_deref()),
            (Some(2525), Some("crm"))
        );
        let r = Config::leer(con(&[("CRM_SMTP_PUERTO", "no")]));
        assert!(matches!(r, Err(ErrorConfig::Invalida("CRM_SMTP_PUERTO", _))));
    }

    #[test]
    fn la_clave_del_correo_nunca_sale_en_debug() {
        let c = Config::leer(con(&[
            ("CRM_SMTP_USUARIO", "crm"),
            ("CRM_SMTP_CLAVE", "clave-secreta"),
        ]))
        .unwrap();
        let texto = format!("{:?}", c.smtp);
        assert!(
            !texto.contains("clave-secreta") && !texto.contains("\"crm\""),
            "{texto}"
        );
    }

    #[test]
    fn por_defecto_escucha_solo_en_esta_maquina() {
        let c = Config::leer(con(&[])).unwrap();
        assert!(c.direccion.ip().is_loopback());
        assert_eq!(c.max_conexiones, 10);
    }

    #[test]
    fn los_origenes_cors_se_leen_y_un_comodin_o_algo_raro_se_rechaza() {
        let c = Config::leer(con(&[(
            "CRM_ORIGENES_CORS",
            "http://localhost:3000, http://localhost:3100",
        )]))
        .unwrap();
        assert_eq!(
            c.origenes_cors,
            ["http://localhost:3000", "http://localhost:3100"]
        );
        assert!(Config::leer(con(&[])).unwrap().origenes_cors.is_empty());
        for malo in [
            "*",
            "localhost:3000",
            "http://localhost:3000/",
            "https://*.renaser.pe",
            "http://",
            "http://localhost:3000/ruta",
        ] {
            assert!(
                matches!(
                    Config::leer(con(&[("CRM_ORIGENES_CORS", malo)])),
                    Err(ErrorConfig::Invalida("CRM_ORIGENES_CORS", _))
                ),
                "{malo}"
            );
        }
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
