//! Cliente de la API de administración de Keycloak para las invitaciones con contraseña (spec 013, D2). Usa una CUENTA DE
//! SERVICIO de permiso mínimo (el cliente confidencial `crm-invitaciones`, con solo `manage-users` del realm): su token sale
//! del flujo `client_credentials` con `oauth2` y las llamadas, con `reqwest` 0.12.28 (los dos ya aprobados; sin crates nuevos).
//! Cada llamada está en la documentación oficial de la API de administración
//! (https://www.keycloak.org/docs-api/latest/rest-api/index.html; la versión 26.8.2 no tiene página propia, solo `latest`):
//! - `POST /admin/realms/{realm}/users` (201 con `Location`; 409 si el usuario ya existe),
//! - `GET /admin/realms/{realm}/users?email=&exact=true` (lista de usuarios),
//! - `PUT /admin/realms/{realm}/users/{id}/execute-actions-email?lifespan=` (cuerpo: lista de acciones; 204).
//!
//! Implementa [`CuentasDeAcceso`]. Nunca imprime el secreto ni el token; los errores a las trazas llevan solo el código HTTP.

use oauth2::basic::BasicClient;
use oauth2::{ClientId, ClientSecret, EndpointNotSet, EndpointSet, TokenResponse, TokenUrl};
use reqwest::{Client, Method, RequestBuilder};
use serde_json::{Value, json};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use time::Duration as Plazo;
use tokio::sync::Semaphore;
use usuarios_application::ports::outbound::{CuentasDeAcceso, ErrorCuentas};
use uuid::Uuid;

/// Tiempo máximo de cada llamada a Keycloak: si no responde, la invitación queda pendiente y se reenvía después.
const TIEMPO_MAXIMO: Duration = Duration::from_secs(5);
/// Llamadas a Keycloak a la vez, como máximo (ARCH-07): las demás esperan su turno.
const LLAMADAS_A_LA_VEZ: usize = 8;
/// Cuánto antes de su vencimiento se deja de usar un token guardado.
const MARGEN_DEL_TOKEN: Duration = Duration::from_secs(30);
/// Cuánto vale un token si Keycloak no dice su `expires_in`.
const VIGENCIA_SIN_DATO: Duration = Duration::from_secs(60);
/// Lo que la persona debe hacer al abrir el enlace de su correo: verificar el correo (`VERIFY_EMAIL`: sin ella Keycloak 26.8.2
/// deja el correo sin verificar aunque se haya abierto el enlace, y el backend solo acepta a quien lo tiene verificado, 013-R7;
/// al venir en la misma lista no manda un segundo correo), poner su contraseña y su segundo factor (013-R8).
const ACCIONES_REQUERIDAS: [&str; 3] = ["VERIFY_EMAIL", "UPDATE_PASSWORD", "CONFIGURE_TOTP"];

/// Datos de la cuenta de servicio. El secreto llega por el entorno, nunca en el código.
pub struct ConfigCuentas {
    /// El emisor del realm, por ejemplo `http://127.0.0.1:18450/realms/crm` (el mismo `KEYCLOAK_EMISOR`).
    pub emisor: String,
    /// El cliente confidencial de la cuenta de servicio (`crm-invitaciones`).
    pub cliente: String,
    /// Su secreto. Nunca se imprime.
    pub secreto: String,
}

/// La configuración de la cuenta de servicio no sirve.
#[derive(Debug, thiserror::Error)]
pub enum ErrorConfigCuentas {
    #[error("el emisor de Keycloak no tiene la forma <servidor>/realms/<realm>")]
    Emisor,
    #[error("URL inválida del punto de token: {0}")]
    Url(String),
    #[error("no se pudo crear el cliente HTTP: {0}")]
    Http(String),
}

type ClienteOauth = BasicClient<EndpointNotSet, EndpointNotSet, EndpointNotSet, EndpointNotSet, EndpointSet>;

/// Todo lo que hace falta con la cuenta configurada.
struct Activo {
    oauth: ClienteOauth,
    http: Client,
    /// `<servidor>/admin/realms/<realm>`.
    admin: String,
    token: Mutex<Option<(String, Instant)>>,
    turnos: Semaphore,
}

/// [`CuentasDeAcceso`] contra la API de administración de Keycloak. Sin configuración, responde
/// [`ErrorCuentas::NoConfigurada`]: invitar con Google sigue funcionando.
pub struct CuentasKeycloak {
    activo: Option<Activo>,
}

/// La respuesta cruda: código, `Location` y cuerpo.
struct Respuesta {
    estado: u16,
    ubicacion: Option<String>,
    cuerpo: Vec<u8>,
}

impl CuentasKeycloak {
    /// Sin cuenta de servicio: toda preparación de cuenta responde `NoConfigurada`.
    pub const fn sin_configurar() -> Self {
        Self { activo: None }
    }

    /// Arma el cliente `oauth2` (secreto por HTTP Basic) con el punto de token del realm y un `reqwest` sin redirecciones
    /// (así no se lo puede desviar a otro servidor) y con tiempo máximo. El punto de token es
    /// `<emisor>/protocol/openid-connect/token` y la administración, `<servidor>/admin/realms/<realm>`.
    pub fn nuevo(c: ConfigCuentas) -> Result<Self, ErrorConfigCuentas> {
        let emisor = c.emisor.trim_end_matches('/');
        let (servidor, realm) = emisor.rsplit_once("/realms/").ok_or(ErrorConfigCuentas::Emisor)?;
        if servidor.is_empty() || realm.is_empty() || realm.contains('/') {
            return Err(ErrorConfigCuentas::Emisor);
        }
        let token_url = TokenUrl::new(format!("{emisor}/protocol/openid-connect/token"))
            .map_err(|e| ErrorConfigCuentas::Url(e.to_string()))?;
        let oauth = BasicClient::new(ClientId::new(c.cliente))
            .set_client_secret(ClientSecret::new(c.secreto))
            .set_token_uri(token_url);
        let http = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(TIEMPO_MAXIMO)
            .build()
            .map_err(|e| ErrorConfigCuentas::Http(e.to_string()))?;
        Ok(Self {
            activo: Some(Activo {
                oauth,
                http,
                admin: format!("{servidor}/admin/realms/{realm}"),
                token: Mutex::new(None),
                turnos: Semaphore::new(LLAMADAS_A_LA_VEZ),
            }),
        })
    }
}

impl Activo {
    /// El token de la cuenta de servicio: el guardado si le falta más que [`MARGEN_DEL_TOKEN`], o uno nuevo con
    /// `exchange_client_credentials` de `oauth2` (flujo `client_credentials`). Si dos llamadas piden a la vez, las dos
    /// piden uno: es inofensivo y evita sostener un candado mientras se espera a la red.
    async fn token(&self) -> Result<String, ErrorCuentas> {
        if let Ok(guardado) = self.token.lock()
            && let Some((t, hasta)) = guardado.as_ref()
            && *hasta > Instant::now()
        {
            return Ok(t.clone());
        }
        let r = self
            .oauth
            .exchange_client_credentials()
            .request_async(&self.http)
            .await
            .map_err(|e| {
                tracing::warn!(error = %e, "Keycloak no dio el token de la cuenta de servicio");
                ErrorCuentas::NoDisponible
            })?;
        let t = r.access_token().secret().clone();
        let vigencia = r
            .expires_in()
            .unwrap_or(VIGENCIA_SIN_DATO)
            .saturating_sub(MARGEN_DEL_TOKEN);
        if let Ok(mut guardado) = self.token.lock() {
            *guardado = Some((t.clone(), Instant::now() + vigencia));
        }
        Ok(t)
    }

    /// Una llamada autenticada: espera turno ([`LLAMADAS_A_LA_VEZ`]), le pone el token y lee la respuesta. Si Keycloak dice 401
    /// (el token guardado ya no sirve), lo descarta y repite UNA vez con uno nuevo.
    async fn llamar(
        &self,
        metodo: Method,
        ruta: &str,
        armar: impl Fn(RequestBuilder) -> RequestBuilder,
    ) -> Result<Respuesta, ErrorCuentas> {
        let _turno = self
            .turnos
            .acquire()
            .await
            .map_err(|_| ErrorCuentas::NoDisponible)?;
        for intento in 0..2 {
            let token = self.token().await?;
            let pedido = armar(
                self.http
                    .request(metodo.clone(), format!("{}{ruta}", self.admin))
                    .bearer_auth(&token),
            );
            let r = pedido.send().await.map_err(|e| {
                tracing::warn!(error = %e.without_url(), "falló una llamada a la API de administración de Keycloak");
                ErrorCuentas::NoDisponible
            })?;
            let estado = r.status().as_u16();
            if estado == 401
                && intento == 0
                && let Ok(mut g) = self.token.lock()
            {
                *g = None;
                continue;
            }
            let ubicacion = r
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned);
            let cuerpo = r.bytes().await.map_err(|_| ErrorCuentas::NoDisponible)?.to_vec();
            return Ok(Respuesta {
                estado,
                ubicacion,
                cuerpo,
            });
        }
        Err(ErrorCuentas::NoDisponible)
    }

    /// Un código inesperado de la API de administración: se anota solo el código y la ruta, nunca el cuerpo.
    fn inesperado(operacion: &str, estado: u16) -> ErrorCuentas {
        tracing::warn!(
            operacion,
            estado,
            "Keycloak respondió algo inesperado a la cuenta de servicio"
        );
        ErrorCuentas::NoDisponible
    }

    /// `POST /users`: crea la cuenta (sin contraseña, habilitada y con el correo SIN verificar: se verifica cuando la persona
    /// sigue el enlace del correo de Keycloak). Devuelve su id, o `None` si ya existía (409).
    async fn crear(&self, correo: &str, nombre: &str) -> Result<Option<Uuid>, ErrorCuentas> {
        let (nombres, apellidos) = partir_nombre(nombre);
        let cuerpo = json!({
            "username": correo, "email": correo, "firstName": nombres, "lastName": apellidos,
            "enabled": true, "emailVerified": false
        })
        .to_string();
        let r = self
            .llamar(Method::POST, "/users", |p| {
                p.header(reqwest::header::CONTENT_TYPE, "application/json")
                    .body(cuerpo.clone())
            })
            .await?;
        match r.estado {
            201 => r
                .ubicacion
                .as_deref()
                .and_then(|u| u.rsplit('/').next())
                .and_then(|id| Uuid::parse_str(id).ok())
                .map(Some)
                .ok_or_else(|| Self::inesperado("crear (sin Location)", 201)),
            409 => Ok(None),
            otro => Err(Self::inesperado("crear", otro)),
        }
    }

    /// `GET /users?email=&exact=true`: la cuenta con ese correo exacto y si su correo ya está verificado.
    async fn buscar(&self, correo: &str) -> Result<Option<(Uuid, bool)>, ErrorCuentas> {
        let r = self
            .llamar(Method::GET, "/users", |p| {
                p.query(&[("email", correo), ("exact", "true"), ("max", "2")])
            })
            .await?;
        if r.estado != 200 {
            return Err(Self::inesperado("buscar", r.estado));
        }
        let v: Value =
            serde_json::from_slice(&r.cuerpo).map_err(|_| Self::inesperado("buscar (cuerpo)", 200))?;
        Ok(v.as_array().and_then(|a| {
            a.iter().find_map(|u| {
                let id = Uuid::parse_str(u.get("id")?.as_str()?).ok()?;
                let mismo = u.get("email")?.as_str()?.eq_ignore_ascii_case(correo);
                mismo.then(|| {
                    (
                        id,
                        u.get("emailVerified").and_then(Value::as_bool).unwrap_or(false),
                    )
                })
            })
        }))
    }

    /// `PUT /users/{id}/execute-actions-email?lifespan=`: Keycloak manda el correo con el enlace para poner contraseña y
    /// segundo factor; el enlace vale `vigencia`.
    async fn pedir_acciones(&self, id: Uuid, vigencia: Plazo) -> Result<(), ErrorCuentas> {
        let segundos = vigencia.whole_seconds().max(60).to_string();
        let cuerpo = json!(ACCIONES_REQUERIDAS).to_string();
        let r = self
            .llamar(Method::PUT, &format!("/users/{id}/execute-actions-email"), |p| {
                p.query(&[("lifespan", segundos.as_str())])
                    .header(reqwest::header::CONTENT_TYPE, "application/json")
                    .body(cuerpo.clone())
            })
            .await?;
        match r.estado {
            204 => Ok(()),
            otro => Err(Self::inesperado("execute-actions-email", otro)),
        }
    }
}

/// Parte el nombre en nombres y apellidos: la primera palabra y lo demás. Si solo hay una palabra, es también el apellido
/// (el perfil de usuario de Keycloak exige los dos).
fn partir_nombre(nombre: &str) -> (String, String) {
    let mut partes = nombre.split_whitespace();
    let primero = partes.next().unwrap_or_default().to_owned();
    let resto = partes.collect::<Vec<_>>().join(" ");
    let apellidos = if resto.is_empty() { primero.clone() } else { resto };
    (primero, apellidos)
}

impl CuentasDeAcceso for CuentasKeycloak {
    /// Crea la cuenta con [`Activo::crear`]; si ya existía, la busca con [`Activo::buscar`]. Si la cuenta ya tiene el correo
    /// verificado (la persona ya entró alguna vez), NO se le piden acciones: así quien invita no puede obligar a una cuenta
    /// ajena a rehacer su contraseña. Si no, pide el correo de acciones con [`Activo::pedir_acciones`], que sirve también
    /// para reenviar. Es idempotente: repetirlo no duplica la cuenta.
    async fn preparar_cuenta(&self, correo: &str, nombre: &str, vigencia: Plazo) -> Result<(), ErrorCuentas> {
        let a = self.activo.as_ref().ok_or(ErrorCuentas::NoConfigurada)?;
        let id = match a.crear(correo, nombre).await? {
            Some(id) => id,
            None => match a.buscar(correo).await? {
                Some((_, true)) => return Ok(()),
                Some((id, false)) => id,
                None => return Err(Activo::inesperado("buscar (no aparece tras el 409)", 409)),
            },
        };
        a.pedir_acciones(id, vigencia).await
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_nombre_se_parte_en_nombres_y_apellidos() {
        assert_eq!(
            partir_nombre("Rosa Quispe Mamani"),
            ("Rosa".into(), "Quispe Mamani".into())
        );
        assert_eq!(partir_nombre("Rosa"), ("Rosa".into(), "Rosa".into()));
    }

    #[test]
    fn el_emisor_tiene_que_ser_un_realm() {
        for malo in [
            "http://kc",
            "http://kc/realms/",
            "/realms/crm",
            "http://kc/realms/a/b",
        ] {
            let r = CuentasKeycloak::nuevo(ConfigCuentas {
                emisor: malo.into(),
                cliente: "c".into(),
                secreto: "s".into(),
            });
            assert!(matches!(r, Err(ErrorConfigCuentas::Emisor)), "{malo}");
        }
        assert!(
            CuentasKeycloak::nuevo(ConfigCuentas {
                emisor: "http://kc:8080/realms/crm/".into(),
                cliente: "c".into(),
                secreto: "s".into(),
            })
            .is_ok()
        );
    }
}
