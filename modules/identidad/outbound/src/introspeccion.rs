//! Introspección de tokens con Keycloak (RFC 7662) usando el cliente de `oauth2` y `reqwest`. Guarda cada
//! respuesta en memoria unos segundos para no preguntar en cada pedido (FR-002).

use identidad_application::ports::{ErrorIntrospeccion, IntrospeccionTokens};
use identidad_domain::DatosToken;
use oauth2::basic::{BasicErrorResponse, BasicRevocationErrorResponse, BasicTokenResponse, BasicTokenType};
use oauth2::{
    AccessToken, Client, ClientId, ClientSecret, EndpointNotSet, EndpointSet, ExtraTokenFields,
    IntrospectionUrl, StandardRevocableToken, StandardTokenIntrospectionResponse, TokenIntrospectionResponse,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Semaphore;

/// Cuánto se guarda una respuesta: una sesión cerrada en Keycloak deja de servir en este tiempo como máximo (SC-002
/// pide menos de 30 s).
const VIGENCIA_CACHE: Duration = Duration::from_secs(15);
/// Tope de sesiones guardadas. Solo se guardan sesiones activas y cada token mide como mucho 4 KB
/// (`identidad_domain::TOPE_TOKEN`): la memoria queda acotada aunque lleguen muchos tokens distintos.
const TOPE_CACHE: usize = 10_000;
/// Llamadas a Keycloak a la vez, como máximo. Las demás esperan su turno: Keycloak no se satura con tokens falsos.
const LLAMADAS_A_LA_VEZ: usize = 32;
/// Tiempo máximo de cada llamada a Keycloak: si no responde, el pedido sale como «no disponible» (FR-008).
const TIEMPO_MAXIMO: Duration = Duration::from_secs(3);

/// Lo que Keycloak agrega a la introspección y el CRM usa: el correo, si está verificado y los roles del realm.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct CamposKeycloak {
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    email_verified: Option<bool>,
    #[serde(default)]
    realm_access: Option<AccesoRealm>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
struct AccesoRealm {
    #[serde(default)]
    roles: Vec<String>,
}

impl ExtraTokenFields for CamposKeycloak {}

type RespuestaKeycloak = StandardTokenIntrospectionResponse<CamposKeycloak, BasicTokenType>;

/// El cliente de `oauth2` con solo el punto de introspección configurado.
type ClienteKeycloak = Client<
    BasicErrorResponse,
    BasicTokenResponse,
    RespuestaKeycloak,
    StandardRevocableToken,
    BasicRevocationErrorResponse,
    EndpointNotSet,
    EndpointNotSet,
    EndpointSet,
    EndpointNotSet,
    EndpointNotSet,
>;

/// Datos para hablar con Keycloak. El secreto llega por el entorno, nunca en el código.
pub struct ConfigKeycloak {
    pub emisor: String,
    pub url_introspeccion: String,
    pub cliente: String,
    pub secreto: String,
}

/// La configuración de Keycloak no sirve.
#[derive(Debug, thiserror::Error)]
pub enum ErrorConfig {
    #[error("URL inválida en {campo}: {detalle}")]
    Url { campo: &'static str, detalle: String },
    #[error("no se pudo crear el cliente HTTP: {0}")]
    Http(String),
}

/// [`IntrospeccionTokens`] contra Keycloak, con caché corta en memoria.
pub struct IntrospeccionKeycloak {
    cliente: ClienteKeycloak,
    http: reqwest::Client,
    emisor: String,
    cliente_id: String,
    cache: Mutex<HashMap<String, (DatosToken, Instant)>>,
    turnos: Semaphore,
}

impl IntrospeccionKeycloak {
    /// Arma el cliente confidencial (secreto por HTTP Basic) y un `reqwest` sin redirecciones (así no se lo puede
    /// desviar a otro servidor) y con tiempo máximo.
    pub fn nuevo(c: ConfigKeycloak) -> Result<Self, ErrorConfig> {
        let url = |campo, v: String| ErrorConfig::Url { campo, detalle: v };
        let introspeccion = IntrospectionUrl::new(c.url_introspeccion)
            .map_err(|e| url("url_introspeccion", e.to_string()))?;
        let cliente_id = c.cliente.clone();
        let cliente: ClienteKeycloak = Client::new(ClientId::new(c.cliente))
            .set_client_secret(ClientSecret::new(c.secreto))
            .set_introspection_url(introspeccion);
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(TIEMPO_MAXIMO)
            .build()
            .map_err(|e| ErrorConfig::Http(e.to_string()))?;
        Ok(Self {
            cliente,
            http,
            emisor: c.emisor,
            cliente_id,
            cache: Mutex::new(HashMap::new()),
            turnos: Semaphore::new(LLAMADAS_A_LA_VEZ),
        })
    }

    /// La respuesta guardada, si sigue vigente.
    fn guardado(&self, token: &str) -> Option<DatosToken> {
        let cache = self.cache.lock().ok()?;
        cache
            .get(token)
            .filter(|(_, hasta)| *hasta > Instant::now())
            .map(|(d, _)| d.clone())
    }

    /// Guarda una sesión activa hasta [`VIGENCIA_CACHE`] o hasta que vence el token, lo que pase antes. Lo inactivo no
    /// se guarda. Si llega al tope, borra lo vencido; si aún no hay sitio, no guarda (las sesiones ya guardadas siguen).
    fn guardar(&self, token: &str, datos: &DatosToken, vence_en: Option<Duration>) {
        if !datos.activo {
            return;
        }
        let Ok(mut cache) = self.cache.lock() else { return };
        let ahora = Instant::now();
        if cache.len() >= TOPE_CACHE {
            cache.retain(|_, (_, hasta)| *hasta > ahora);
            if cache.len() >= TOPE_CACHE {
                return;
            }
        }
        let vigencia = vence_en.map_or(VIGENCIA_CACHE, |v| v.min(VIGENCIA_CACHE));
        cache.insert(token.to_owned(), (datos.clone(), ahora + vigencia));
    }

    /// Traduce la respuesta de Keycloak a [`DatosToken`]. Un token de otro emisor, o que no es para este backend
    /// (`aud` sin su cliente), se trata como inactivo.
    fn traducir(&self, r: &RespuestaKeycloak) -> DatosToken {
        let extra = r.extra_fields();
        let iss = r.iss().map(str::to_owned);
        if r.active() && iss.as_deref() != Some(self.emisor.as_str()) {
            tracing::warn!(emisor = ?iss, "token activo de otro emisor: se rechaza");
            return DatosToken::default();
        }
        if r.active() && !r.aud().is_some_and(|a| a.contains(&self.cliente_id)) {
            tracing::warn!("token activo que no es para este backend (aud): se rechaza");
            return DatosToken::default();
        }
        DatosToken {
            activo: r.active(),
            emisor: iss,
            sujeto: r.sub().map(str::to_owned),
            correo: extra.email.clone(),
            correo_verificado: extra.email_verified.unwrap_or(false),
            roles: extra.realm_access.clone().map(|a| a.roles).unwrap_or_default(),
            cliente: r.client_id().map(|c| c.as_str().to_owned()),
        }
    }
}

/// Cuánto le falta al token para vencer según su `exp` (segundos Unix); `None` si no lo dice.
fn vence_en(r: &RespuestaKeycloak) -> Option<Duration> {
    let exp = u64::try_from(r.exp()?.timestamp()).ok()?;
    let ahora = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    Some(Duration::from_secs(exp.saturating_sub(ahora)))
}

impl IntrospeccionTokens for IntrospeccionKeycloak {
    /// Primero la caché; si no está, espera turno ([`LLAMADAS_A_LA_VEZ`]) y pregunta a Keycloak con
    /// `introspect(...).request_async(...)` de `oauth2`. Cualquier falla de red o respuesta rara es [`ErrorIntrospeccion`]: el pedido no pasa.
    async fn introspectar(&self, token: &str) -> Result<DatosToken, ErrorIntrospeccion> {
        if let Some(d) = self.guardado(token) {
            return Ok(d);
        }
        let _turno = self
            .turnos
            .acquire()
            .await
            .map_err(|e| ErrorIntrospeccion(e.to_string()))?;
        let acceso = AccessToken::new(token.to_owned());
        let r = self
            .cliente
            .introspect(&acceso)
            .request_async(&self.http)
            .await
            .map_err(|e| ErrorIntrospeccion(e.to_string()))?;
        let datos = self.traducir(&r);
        self.guardar(token, &datos, vence_en(&r));
        Ok(datos)
    }
}
