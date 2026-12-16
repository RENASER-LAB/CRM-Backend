//! La configuración del servidor de correo y sus reglas de seguridad. Se valida una sola vez al arrancar: una
//! configuración que rompe una regla no existe como valor, y el servicio no arranca (010-R9, R10 y R11).

use lettre::message::Mailbox;
use std::fmt;
use std::net::IpAddr;
use std::time::Duration;

/// Cómo se conecta el servicio al servidor de correo según el entorno.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModoSmtp {
    /// Desarrollo: sin TLS, solo contra un host de loopback (Mailpit) y sin credenciales.
    Local,
    /// Producción: TLS desde la primera palabra (puerto 465, RFC 8314). Valida el certificado.
    TlsImplicito,
    /// Producción: conexión normal que **debe** pasar a TLS con STARTTLS (puerto 587, RFC 3207) antes de mandar la clave o
    /// el correo. Si el servidor no lo ofrece, no se manda nada.
    Starttls,
}

impl ModoSmtp {
    /// Lee el texto de `CRM_SMTP_MODO`.
    fn desde_texto(texto: &str) -> Result<Self, ErrorConfigSmtp> {
        match texto {
            "local" => Ok(Self::Local),
            "tls-implicito" => Ok(Self::TlsImplicito),
            "starttls" => Ok(Self::Starttls),
            _ => Err(ErrorConfigSmtp::ModoDesconocido),
        }
    }

    /// El puerto estándar de cada modo: Mailpit (1025), SMTPS (465) o submission (587).
    const fn puerto_por_defecto(self) -> u16 {
        match self {
            Self::Local => 1025,
            Self::TlsImplicito => 465,
            Self::Starttls => 587,
        }
    }
}

/// Lo que dice la configuración del servidor de correo, sin validar. Los textos vienen del entorno.
#[derive(Clone, Copy)]
pub struct DatosSmtp<'a> {
    pub modo: &'a str,
    pub host: &'a str,
    pub puerto: Option<u16>,
    pub usuario: Option<&'a str>,
    pub clave: Option<&'a str>,
    pub remitente: &'a str,
}

/// Por qué una configuración de correo no sirve. Los mensajes no llevan la clave ni el usuario.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorConfigSmtp {
    #[error("CRM_SMTP_MODO tiene que ser «local», «tls-implicito» o «starttls»")]
    ModoDesconocido,
    #[error("CRM_SMTP_HOST no es un nombre o una IP válidos")]
    HostInvalido,
    #[error(
        "en modo local solo se acepta un host de loopback (localhost, 127.0.0.1 o ::1): sin TLS no se manda correo a otro"
    )]
    LocalSoloLoopback,
    #[error("en modo local no se aceptan usuario ni clave: irían en texto plano")]
    LocalSinCredenciales,
    #[error("los modos con TLS exigen CRM_SMTP_USUARIO y CRM_SMTP_CLAVE")]
    FaltanCredenciales,
    #[error("CRM_SMTP_REMITENTE no es una dirección válida (por ejemplo «CRM Renaser <crm@renaser.pe>»)")]
    RemitenteInvalido,
    #[error("no se pudo preparar la conexión TLS con el servidor de correo")]
    Tls,
}

/// La configuración ya validada del servidor de correo.
#[derive(Clone)]
pub struct ConfigSmtp {
    pub(crate) modo: ModoSmtp,
    pub(crate) host: String,
    pub(crate) puerto: u16,
    pub(crate) credenciales: Option<(String, String)>,
    pub(crate) remitente: Mailbox,
    pub(crate) tiempo: Duration,
}

/// Tiempo máximo de un envío completo (conectar, TLS, autenticar y mandar). Es menor que el arriendo de la cola.
const TIEMPO_POR_DEFECTO: Duration = Duration::from_secs(30);

/// ¿Es un host de esta misma máquina? `localhost` o una IP de loopback escrita completa (`127.0.0.1`, `::1`). Lo demás,
/// aunque lo parezca (`127.0.0.1.otro.com`, `localhost.otro.com`), no lo es.
fn es_loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Un nombre de host de letras, números, puntos y guiones, o una IP: sin espacios, rutas ni credenciales pegadas.
fn host_valido(host: &str) -> bool {
    host.parse::<IpAddr>().is_ok()
        || (!host.is_empty()
            && host.len() <= 253
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
            && !host.starts_with(['.', '-'])
            && !host.ends_with(['.', '-']))
}

impl ConfigSmtp {
    /// Valida la configuración: el modo, el host, las credenciales que cada modo pide o prohíbe y el remitente.
    /// `local` solo con loopback y sin credenciales; `tls-implicito` y `starttls` con usuario y clave.
    pub fn validar(d: DatosSmtp<'_>) -> Result<Self, ErrorConfigSmtp> {
        let modo = ModoSmtp::desde_texto(d.modo)?;
        let host = d.host.trim();
        if !host_valido(host) {
            return Err(ErrorConfigSmtp::HostInvalido);
        }
        let remitente: Mailbox = d
            .remitente
            .parse()
            .map_err(|_| ErrorConfigSmtp::RemitenteInvalido)?;
        let vacio = |t: Option<&str>| t.is_none_or(str::is_empty);
        let credenciales = match modo {
            ModoSmtp::Local => {
                if !es_loopback(host) {
                    return Err(ErrorConfigSmtp::LocalSoloLoopback);
                }
                if !vacio(d.usuario) || !vacio(d.clave) {
                    return Err(ErrorConfigSmtp::LocalSinCredenciales);
                }
                None
            }
            ModoSmtp::TlsImplicito | ModoSmtp::Starttls => match (d.usuario, d.clave) {
                (Some(u), Some(c)) if !u.is_empty() && !c.is_empty() => Some((u.to_owned(), c.to_owned())),
                _ => return Err(ErrorConfigSmtp::FaltanCredenciales),
            },
        };
        Ok(Self {
            modo,
            host: host.to_owned(),
            puerto: d.puerto.unwrap_or_else(|| modo.puerto_por_defecto()),
            credenciales,
            remitente,
            tiempo: TIEMPO_POR_DEFECTO,
        })
    }

    /// Cambia el tiempo máximo de un envío completo (por defecto 30 s). Sirve en las pruebas.
    #[must_use]
    pub fn con_tiempo_por_envio(mut self, tiempo: Duration) -> Self {
        self.tiempo = tiempo;
        self
    }

    /// El tiempo máximo de un envío completo. La cola lo usa para comprobar que su arriendo cubre un lote entero.
    pub fn tiempo_por_envio(&self) -> Duration {
        self.tiempo
    }

    /// El modo de conexión.
    pub fn modo(&self) -> ModoSmtp {
        self.modo
    }

    /// El puerto al que se conecta.
    pub fn puerto(&self) -> u16 {
        self.puerto
    }
}

impl fmt::Debug for ConfigSmtp {
    /// Muestra la configuración sin el usuario ni la clave: nunca se imprimen (010-R9).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConfigSmtp")
            .field("modo", &self.modo)
            .field("host", &self.host)
            .field("puerto", &self.puerto)
            .field("credenciales", &self.credenciales.as_ref().map(|_| "***"))
            .field("remitente", &self.remitente.email.to_string())
            .finish()
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn base() -> DatosSmtp<'static> {
        DatosSmtp {
            modo: "local",
            host: "127.0.0.1",
            puerto: None,
            usuario: None,
            clave: None,
            remitente: "CRM Renaser <crm@renaser.pe>",
        }
    }

    fn tls(modo: &'static str) -> DatosSmtp<'static> {
        DatosSmtp {
            modo,
            host: "smtp.renaser.pe",
            usuario: Some("crm"),
            clave: Some("clave-secreta"),
            ..base()
        }
    }

    // Aceptación: 010-R10
    #[test]
    fn el_modo_local_solo_acepta_hosts_de_loopback() {
        for bueno in ["localhost", "LOCALHOST", "127.0.0.1", "127.1.2.3", "::1"] {
            assert!(
                ConfigSmtp::validar(DatosSmtp {
                    host: bueno,
                    ..base()
                })
                .is_ok(),
                "{bueno}"
            );
        }
        for malo in [
            "smtp.renaser.pe",
            "10.0.0.5",
            "0.0.0.0",
            "127.0.0.1.otro.com",
            "localhost.otro.com",
            "8.8.8.8",
        ] {
            assert_eq!(
                ConfigSmtp::validar(DatosSmtp { host: malo, ..base() }).unwrap_err(),
                ErrorConfigSmtp::LocalSoloLoopback,
                "{malo}"
            );
        }
    }

    // Aceptación: 010-R10
    #[test]
    fn el_modo_local_no_acepta_credenciales() {
        let con_clave = DatosSmtp {
            clave: Some("x"),
            ..base()
        };
        assert_eq!(
            ConfigSmtp::validar(con_clave).unwrap_err(),
            ErrorConfigSmtp::LocalSinCredenciales
        );
        let con_usuario = DatosSmtp {
            usuario: Some("x"),
            ..base()
        };
        assert_eq!(
            ConfigSmtp::validar(con_usuario).unwrap_err(),
            ErrorConfigSmtp::LocalSinCredenciales
        );
    }

    // Aceptación: 010-R11
    #[test]
    fn los_modos_con_tls_exigen_usuario_y_clave_y_aceptan_cualquier_host() {
        for modo in ["tls-implicito", "starttls"] {
            assert!(ConfigSmtp::validar(tls(modo)).is_ok());
            for sin in [
                DatosSmtp {
                    usuario: None,
                    ..tls(modo)
                },
                DatosSmtp {
                    clave: None,
                    ..tls(modo)
                },
                DatosSmtp {
                    clave: Some(""),
                    ..tls(modo)
                },
            ] {
                assert_eq!(
                    ConfigSmtp::validar(sin).unwrap_err(),
                    ErrorConfigSmtp::FaltanCredenciales
                );
            }
        }
    }

    // Aceptación: 010-R9
    #[test]
    fn cada_modo_trae_su_puerto_y_se_puede_cambiar() {
        assert_eq!(ConfigSmtp::validar(base()).unwrap().puerto(), 1025);
        assert_eq!(ConfigSmtp::validar(tls("tls-implicito")).unwrap().puerto(), 465);
        assert_eq!(ConfigSmtp::validar(tls("starttls")).unwrap().puerto(), 587);
        let c = ConfigSmtp::validar(DatosSmtp {
            puerto: Some(2525),
            ..tls("starttls")
        })
        .unwrap();
        assert_eq!(c.puerto(), 2525);
    }

    // Aceptación: 010-R9
    #[test]
    fn un_modo_host_o_remitente_invalidos_se_rechazan() {
        assert_eq!(
            ConfigSmtp::validar(DatosSmtp {
                modo: "tls",
                ..base()
            })
            .unwrap_err(),
            ErrorConfigSmtp::ModoDesconocido
        );
        assert_eq!(
            ConfigSmtp::validar(DatosSmtp { modo: "", ..base() }).unwrap_err(),
            ErrorConfigSmtp::ModoDesconocido
        );
        for host in [
            "",
            "host con espacios",
            "usuario@host",
            "host/ruta",
            "-host",
            "host.",
        ] {
            assert_eq!(
                ConfigSmtp::validar(DatosSmtp {
                    host,
                    ..tls("starttls")
                })
                .unwrap_err(),
                ErrorConfigSmtp::HostInvalido,
                "{host:?}"
            );
        }
        assert_eq!(
            ConfigSmtp::validar(DatosSmtp {
                remitente: "no es un correo",
                ..base()
            })
            .unwrap_err(),
            ErrorConfigSmtp::RemitenteInvalido
        );
    }

    // Aceptación: 010-R9, 010-R14
    #[test]
    fn la_clave_y_el_usuario_nunca_salen_en_debug_ni_en_los_errores() {
        let c = ConfigSmtp::validar(tls("starttls")).unwrap();
        let texto = format!("{c:?}");
        assert!(
            !texto.contains("clave-secreta") && !texto.contains("crm\""),
            "{texto}"
        );
        assert!(texto.contains("***"));
        let e = ConfigSmtp::validar(DatosSmtp {
            host: "mal host",
            ..tls("starttls")
        })
        .unwrap_err();
        assert!(!e.to_string().contains("clave-secreta"));
    }
}
