//! El adaptador de correo contra un servidor SMTP de mentira hecho aquí mismo (un `TcpListener` que habla lo justo de
//! SMTP), sin base ni red externa: lo que manda, cómo clasifica los fallos y que los modos con TLS no aceptan texto plano
//! (spec 010: 010-R5, R8, R10, R11 y R14).
#![allow(clippy::unwrap_used, clippy::panic)]

use kernel::EmpresaId;
use notificaciones_application::ports::outbound::EnviarCorreo;
use notificaciones_domain::{DatosEnvio, Envio, EnvioId, FalloEnvio};
use notificaciones_outbound::{ConfigSmtp, CorreoSmtp, DatosSmtp};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use uuid::Uuid;

/// Qué hace el servidor de mentira.
#[derive(Clone, Copy)]
struct Guion {
    /// La respuesta a `RCPT TO`.
    rcpt: &'static str,
    /// Si anuncia `STARTTLS` en su `EHLO` (aunque no sepa hacer TLS: a la prueba le basta que lo anuncie).
    ofrece_starttls: bool,
    /// Si, tras la bienvenida, no dice nada más (para probar el tiempo máximo).
    mudo: bool,
}

impl Guion {
    const ACEPTA: Self = Self {
        rcpt: "250 ok",
        ofrece_starttls: false,
        mudo: false,
    };
}

/// Lo que el servidor de mentira vio: cada línea del cliente y, si llegó, el mensaje completo.
#[derive(Default)]
struct Visto {
    lineas: Vec<String>,
    mensaje: Option<String>,
}

struct Servidor {
    puerto: u16,
    visto: Arc<Mutex<Visto>>,
}

impl Servidor {
    /// Las líneas de comando que dijo el cliente, en orden.
    fn comandos(&self) -> Vec<String> {
        self.visto.lock().unwrap().lineas.clone()
    }

    /// ¿Alguna línea del cliente empieza con alguno de estos comandos? (`MAIL`, `RCPT`, `DATA` o `AUTH`).
    fn recibio(&self, comandos: &[&str]) -> bool {
        self.comandos().iter().any(|l| {
            let l = l.to_ascii_uppercase();
            comandos.iter().any(|c| l.starts_with(c))
        })
    }

    fn mensaje(&self) -> Option<String> {
        self.visto.lock().unwrap().mensaje.clone()
    }
}

/// Levanta el servidor de mentira en un puerto libre de loopback y lo deja atendiendo conexiones.
async fn servidor(guion: Guion) -> Servidor {
    let escucha = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let puerto = escucha.local_addr().unwrap().port();
    let visto = Arc::new(Mutex::new(Visto::default()));
    let compartido = Arc::clone(&visto);
    tokio::spawn(async move {
        loop {
            let Ok((socket, _)) = escucha.accept().await else {
                return;
            };
            tokio::spawn(atender(socket, guion, Arc::clone(&compartido)));
        }
    });
    Servidor { puerto, visto }
}

/// Atiende una conexión: saluda y contesta comando por comando hasta `QUIT` o hasta que el cliente se vaya.
async fn atender(socket: tokio::net::TcpStream, guion: Guion, visto: Arc<Mutex<Visto>>) {
    let (lectura, mut escritura) = socket.into_split();
    let mut lectura = BufReader::new(lectura);
    if escritura
        .write_all(b"220 localhost ESMTP de prueba\r\n")
        .await
        .is_err()
        || guion.mudo
    {
        tokio::time::sleep(Duration::from_secs(30)).await;
        return;
    }
    let mut crudo = Vec::new();
    loop {
        crudo.clear();
        if lectura.read_until(b'\n', &mut crudo).await.unwrap_or(0) == 0 {
            return;
        }
        let linea = String::from_utf8_lossy(&crudo).trim_end().to_owned();
        visto.lock().unwrap().lineas.push(linea.clone());
        let mayus = linea.to_ascii_uppercase();
        let respuesta: String = if mayus.starts_with("EHLO") || mayus.starts_with("HELO") {
            let starttls = if guion.ofrece_starttls {
                "250-STARTTLS\r\n"
            } else {
                ""
            };
            format!("250-localhost\r\n250-8BITMIME\r\n{starttls}250 OK\r\n")
        } else if mayus.starts_with("STARTTLS") {
            "220 listo para TLS\r\n".into()
        } else if mayus.starts_with("MAIL FROM") {
            "250 ok\r\n".into()
        } else if mayus.starts_with("RCPT TO") {
            format!("{}\r\n", guion.rcpt)
        } else if mayus.starts_with("DATA") {
            let mut mensaje = String::new();
            escritura.write_all(b"354 escribe\r\n").await.unwrap();
            loop {
                crudo.clear();
                if lectura.read_until(b'\n', &mut crudo).await.unwrap_or(0) == 0 {
                    return;
                }
                let l = String::from_utf8_lossy(&crudo).into_owned();
                if l.trim_end() == "." {
                    break;
                }
                mensaje.push_str(&l);
            }
            visto.lock().unwrap().mensaje = Some(mensaje);
            "250 aceptado\r\n".into()
        } else if mayus.starts_with("QUIT") {
            let _ = escritura.write_all(b"221 adios\r\n").await;
            return;
        } else {
            "500 no entendido\r\n".into()
        };
        if escritura.write_all(respuesta.as_bytes()).await.is_err() {
            return;
        }
    }
}

fn config(modo: &str, puerto: u16) -> ConfigSmtp {
    let tls = modo != "local";
    ConfigSmtp::validar(DatosSmtp {
        modo,
        host: if tls { "localhost" } else { "127.0.0.1" },
        puerto: Some(puerto),
        usuario: tls.then_some("crm"),
        clave: tls.then_some("clave-secreta"),
        remitente: "CRM Renaser <crm@renaser.pe>",
    })
    .unwrap()
    .con_tiempo_por_envio(Duration::from_secs(5))
}

/// El motivo de un fallo pasajero; la prueba se cae si el fallo es permanente.
fn motivo_pasajero(r: Result<(), FalloEnvio>) -> String {
    match r {
        Err(FalloEnvio::Transitorio(m)) => m.como_texto().to_owned(),
        otro => panic!("se esperaba un fallo pasajero y fue {otro:?}"),
    }
}

fn envio(id: u128) -> Envio {
    Envio::cargar(
        EnvioId::desde(Uuid::from_u128(id)),
        EmpresaId::desde(Uuid::from_u128(9)),
        1,
        &DatosEnvio {
            clave: "prueba:1",
            correo: "rosa@renaser.pe",
            nombre: "Rosa Quispe",
            asunto: "Te agregaron a Escuela Renaser",
            cuerpo: "Hola Rosa:\r\n\r\nTe agregaron a la empresa.",
        },
    )
    .unwrap()
}

// Aceptación: 010-R6
#[tokio::test]
async fn en_modo_local_manda_el_correo_con_su_message_id_fijo() {
    let s = servidor(Guion::ACEPTA).await;
    let correo = CorreoSmtp::nuevo(&config("local", s.puerto)).unwrap();
    correo.enviar(&envio(7)).await.unwrap();
    let m = s.mensaje().expect("el servidor recibió el mensaje");
    assert!(m.contains("rosa@renaser.pe"), "{m}");
    assert!(m.contains("crm@renaser.pe"), "{m}");
    assert!(m.contains("Subject: Te agregaron a Escuela Renaser"), "{m}");
    assert!(
        m.contains(&format!("Message-ID: <{}@renaser.pe>", Uuid::from_u128(7))),
        "{m}"
    );
    assert!(m.contains("Te agregaron a la empresa."), "{m}");
    assert!(m.contains("text/plain"), "{m}");
    assert!(!s.recibio(&["AUTH"]), "en modo local no hay credenciales");
}

// Aceptación: 010-R14
#[tokio::test]
async fn un_rechazo_5xx_es_permanente_y_el_motivo_no_repite_la_direccion() {
    let s = servidor(Guion {
        rcpt: "550 5.1.1 <rosa@renaser.pe> user unknown",
        ..Guion::ACEPTA
    })
    .await;
    let correo = CorreoSmtp::nuevo(&config("local", s.puerto)).unwrap();
    let FalloEnvio::Permanente(motivo) = correo.enviar(&envio(1)).await.unwrap_err() else {
        panic!("un 550 debe ser permanente");
    };
    assert!(
        motivo.como_texto().contains("smtp 550"),
        "{}",
        motivo.como_texto()
    );
    assert!(
        !motivo.como_texto().contains("rosa"),
        "el motivo no debe llevar el correo"
    );
}

#[tokio::test]
async fn una_respuesta_4xx_es_pasajera() {
    let s = servidor(Guion {
        rcpt: "451 4.3.0 intenta mas tarde",
        ..Guion::ACEPTA
    })
    .await;
    let correo = CorreoSmtp::nuevo(&config("local", s.puerto)).unwrap();
    let FalloEnvio::Transitorio(motivo) = correo.enviar(&envio(1)).await.unwrap_err() else {
        panic!("un 451 debe ser pasajero");
    };
    assert!(motivo.como_texto().contains("smtp 451"));
}

#[tokio::test]
async fn un_servidor_apagado_es_un_fallo_pasajero() {
    let libre = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let puerto = libre.local_addr().unwrap().port();
    drop(libre);
    let correo = CorreoSmtp::nuevo(&config("local", puerto)).unwrap();
    assert!(matches!(
        correo.enviar(&envio(1)).await,
        Err(FalloEnvio::Transitorio(_))
    ));
}

#[tokio::test]
async fn un_servidor_que_no_responde_vence_por_tiempo_y_es_pasajero() {
    let s = servidor(Guion {
        mudo: true,
        ..Guion::ACEPTA
    })
    .await;
    let c = config("local", s.puerto).con_tiempo_por_envio(Duration::from_millis(300));
    let correo = CorreoSmtp::nuevo(&c).unwrap();
    let t = std::time::Instant::now();
    assert!(matches!(
        correo.enviar(&envio(1)).await,
        Err(FalloEnvio::Transitorio(_))
    ));
    assert!(t.elapsed() < Duration::from_secs(5), "tardó {:?}", t.elapsed());
}

// Aceptación: 010-R11
#[tokio::test]
async fn un_servidor_sin_starttls_no_recibe_ni_la_clave_ni_el_correo() {
    let s = servidor(Guion::ACEPTA).await;
    let correo = CorreoSmtp::nuevo(&config("starttls", s.puerto)).unwrap();
    let motivo = motivo_pasajero(correo.enviar(&envio(1)).await);
    assert!(motivo.contains("STARTTLS"), "{motivo}");
    assert!(
        !s.recibio(&["AUTH", "MAIL", "RCPT", "DATA"]),
        "visto: {:?}",
        s.comandos()
    );
    assert!(s.mensaje().is_none());
    assert!(!s.comandos().concat().contains("clave-secreta"));
}

// Aceptación: 010-R11
#[tokio::test]
async fn un_servidor_que_anuncia_starttls_pero_no_hace_tls_tampoco_recibe_nada() {
    let s = servidor(Guion {
        ofrece_starttls: true,
        ..Guion::ACEPTA
    })
    .await;
    let correo = CorreoSmtp::nuevo(&config("starttls", s.puerto)).unwrap();
    motivo_pasajero(correo.enviar(&envio(1)).await);
    assert!(
        s.comandos().concat().contains("\u{16}\u{3}"),
        "el cliente debió empezar el saludo de TLS (ClientHello): {:?}",
        s.comandos()
    );
    assert!(
        s.comandos()
            .iter()
            .any(|c| c.to_ascii_uppercase().starts_with("STARTTLS")),
        "sí lo intentó"
    );
    assert!(
        !s.recibio(&["AUTH", "MAIL", "RCPT", "DATA"]),
        "visto: {:?}",
        s.comandos()
    );
    assert!(s.mensaje().is_none());
}

// Aceptación: 010-R11
#[tokio::test]
async fn el_tls_implicito_contra_un_servidor_de_texto_plano_no_manda_nada() {
    let s = servidor(Guion::ACEPTA).await;
    let correo = CorreoSmtp::nuevo(&config("tls-implicito", s.puerto)).unwrap();
    motivo_pasajero(correo.enviar(&envio(1)).await);
    assert!(
        s.comandos().concat().contains("\u{16}\u{3}"),
        "el cliente debió empezar el saludo de TLS (ClientHello): {:?}",
        s.comandos()
    );
    assert!(
        !s.recibio(&["AUTH", "MAIL", "RCPT", "DATA"]),
        "visto: {:?}",
        s.comandos()
    );
    assert!(s.mensaje().is_none());
}

#[test]
fn el_adaptador_se_arma_para_cada_modo() {
    for modo in ["local", "tls-implicito", "starttls"] {
        assert!(CorreoSmtp::nuevo(&config(modo, 2525)).is_ok(), "{modo}");
    }
}
