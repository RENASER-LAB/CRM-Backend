//! El adaptador de salida del correo: manda cada envío por SMTP con `lettre` (Tokio y TLS con rustls). Es el único lugar
//! que conoce a `lettre`: el dominio y la aplicación solo ven [`EnviarCorreo`]. Los modos con TLS nunca vuelven a texto
//! plano: o negocian TLS y validan el certificado, o no mandan nada (010-R11).

use crate::config_smtp::{ConfigSmtp, ErrorConfigSmtp, ModoSmtp};
use lettre::address::Address;
use lettre::message::header::ContentType;
use lettre::message::{Mailbox, Message};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::{AsyncSmtpTransportBuilder, Error as ErrorSmtp};
use lettre::{AsyncSmtpTransport, AsyncTransport, Tokio1Executor};
use notificaciones_application::ports::outbound::EnviarCorreo;
use notificaciones_domain::{Envio, FalloEnvio, Motivo};
use std::future::Future;
use std::time::Duration;

/// Las respuestas SMTP de autenticación (530, 534, 535 y 538): el servidor rechaza al **servicio**, no al correo. Es un
/// problema de configuración que se arregla sin tocar el envío, así que se reintenta en vez de darlo por perdido.
const CODIGOS_DE_AUTENTICACION: [u16; 4] = [530, 534, 535, 538];

/// Manda correos por SMTP con el transporte de `lettre`, que se arma una sola vez al arrancar.
pub struct CorreoSmtp {
    transporte: AsyncSmtpTransport<Tokio1Executor>,
    remitente: Mailbox,
    tiempo: Duration,
}

impl CorreoSmtp {
    /// Arma el transporte según el modo: `local` sin TLS; `tls-implicito` con TLS desde el inicio
    /// ([`AsyncSmtpTransport::relay`]); `starttls` con STARTTLS obligatorio ([`AsyncSmtpTransport::starttls_relay`]).
    /// Los dos últimos validan el certificado contra las CA del sistema y fijan la clave solo después de cifrar. Falla si
    /// no se puede preparar TLS (por ejemplo, el host no es un nombre válido para un certificado).
    pub fn nuevo(config: &ConfigSmtp) -> Result<Self, ErrorConfigSmtp> {
        let base: AsyncSmtpTransportBuilder = match config.modo {
            ModoSmtp::Local => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(config.host.as_str()),
            ModoSmtp::TlsImplicito => {
                AsyncSmtpTransport::<Tokio1Executor>::relay(&config.host).map_err(|_| ErrorConfigSmtp::Tls)?
            }
            ModoSmtp::Starttls => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&config.host)
                .map_err(|_| ErrorConfigSmtp::Tls)?,
        }
        .port(config.puerto)
        .timeout(Some(config.tiempo));
        let base = match &config.credenciales {
            Some((usuario, clave)) => base.credentials(Credentials::new(usuario.clone(), clave.clone())),
            None => base,
        };
        Ok(Self {
            transporte: base.build(),
            remitente: config.remitente.clone(),
            tiempo: config.tiempo,
        })
    }

    /// Arma el mensaje: texto plano, de `remitente` al destinatario, con un `Message-ID` fijo por envío (el id del envío
    /// en el dominio del remitente) para que un reenvío tras una caída se reconozca. Si la dirección del destinatario no
    /// la acepta `lettre`, el fallo es permanente: reintentar no la arregla.
    fn mensaje(&self, envio: &Envio) -> Result<Message, FalloEnvio> {
        let c = envio.contenido();
        let direccion: Address = c
            .correo()
            .como_texto()
            .parse()
            .map_err(|_| permanente("dirección de destino no válida"))?;
        let destino = Mailbox::new(Some(c.nombre().como_texto().to_owned()), direccion);
        Message::builder()
            .from(self.remitente.clone())
            .to(destino)
            .subject(c.asunto().como_texto())
            .message_id(Some(format!(
                "<{}@{}>",
                envio.id().valor(),
                self.remitente.email.domain()
            )))
            .header(ContentType::TEXT_PLAIN)
            .body(c.cuerpo().como_texto().to_owned())
            .map_err(|_| permanente("no se pudo armar el mensaje"))
    }
}

/// Un fallo permanente con un motivo fijo.
fn permanente(motivo: &str) -> FalloEnvio {
    FalloEnvio::Permanente(Motivo::nuevo(motivo))
}

/// Un fallo pasajero con un motivo fijo.
fn transitorio(motivo: &str) -> FalloEnvio {
    FalloEnvio::Transitorio(Motivo::nuevo(motivo))
}

/// Clasifica el error de `lettre` en un fallo con un motivo corto y fijo: nunca el texto del servidor ni la dirección (el
/// servidor suele repetirla en su respuesta) ni nada de la configuración. Solo el código numérico de SMTP.
fn clasificar(e: &ErrorSmtp) -> FalloEnvio {
    let codigo = e.status().map(u16::from);
    if e.is_permanent() {
        let c = codigo.unwrap_or(0);
        return if CODIGOS_DE_AUTENTICACION.contains(&c) {
            transitorio(&format!(
                "el servidor SMTP rechazó la autenticación del servicio (smtp {c})"
            ))
        } else {
            permanente(&format!("el servidor SMTP rechazó el correo (smtp {c})"))
        };
    }
    if e.is_transient() {
        return transitorio(&format!(
            "respuesta temporal del servidor SMTP (smtp {})",
            codigo.unwrap_or(0)
        ));
    }
    if e.is_timeout() {
        return transitorio("tiempo agotado hablando con el servidor SMTP");
    }
    if e.is_tls() {
        return transitorio("no se pudo establecer TLS con el servidor SMTP");
    }
    if e.is_client() {
        return transitorio("el servidor SMTP no ofrece lo que exige el modo (por ejemplo STARTTLS)");
    }
    transitorio("no se pudo hablar con el servidor SMTP")
}

impl EnviarCorreo for CorreoSmtp {
    /// Arma el mensaje con [`Self::mensaje`] y lo manda con el transporte; clasifica el error con [`clasificar`]. `lettre`
    /// 0.11.26 solo pone tiempo máximo a la conexión TCP, no a lo que dice el servidor después: por eso todo el envío va
    /// dentro de un `tokio::time::timeout` propio, y un servidor mudo no deja la tarea colgada. No hay transacción de
    /// base abierta mientras espera: la cola ya soltó la conexión antes de llamarlo.
    fn enviar(&self, envio: &Envio) -> impl Future<Output = Result<(), FalloEnvio>> + Send {
        let mensaje = self.mensaje(envio);
        async move {
            let mensaje = mensaje?;
            match tokio::time::timeout(self.tiempo, self.transporte.send(mensaje)).await {
                Ok(resultado) => resultado.map(|_| ()).map_err(|e| clasificar(&e)),
                Err(_) => Err(transitorio("tiempo agotado hablando con el servidor SMTP")),
            }
        }
    }
}
