//! Un contacto escribe a un número de WhatsApp: registra su mensaje con el caso de uso `RecibirMensajes`, igual que lo hará la
//! conexión con WhatsApp cuando se escriba. No tiene ruta HTTP, así que el E2E (`scripts/e2e.sh`) y los datos de demo
//! (`scripts/datos-demo.sh`) abren sus chats con este ejecutable, contra la base de prueba o de desarrollo y nunca contra producción.
//!
//! Uso: `DATABASE_URL=… recibir_mensaje <empresa> <numero> <telefono_contacto> <id_externo> [texto] [tema]`, donde `<numero>` es el id
//! del canal del número. Escribe en la salida estándar `{"conversacion_id","mensaje_id","duplicado","chat_nuevo"}` y sale con 0; si el
//! caso de uso lo rechaza (por ejemplo, un número que no es una línea de WhatsApp de la empresa), explica por qué en la salida de errores
//! y sale con 1; cualquier otro fallo (argumentos, base que no responde) sale con 2. Solo corre contra una base en `127.0.0.1` o
//! `localhost`: con otra se niega. Repetir el mismo `id_externo` no duplica nada.
//! Relacionado con `crm_api::encolador_de_plantillas` (el servicio de mensajería que arma).

use conversaciones_application::{EntranteDeContacto, ErrorChats, RecibirMensajes};
use empresas_application::ServicioConsultasEmpresas;
use empresas_outbound::LecturaEmpresasPg;
use kernel::{CanalId, EmpresaId};
use serde_json::json;
use std::process::ExitCode;
use std::sync::Arc;
use uuid::Uuid;

/// Por qué no se registró: el caso de uso lo rechazó (sale con 1) o falló otra cosa, como la conexión o los argumentos (sale con 2).
enum Falla {
    Rechazado(ErrorChats),
    Otra(Box<dyn std::error::Error>),
}

impl<E: Into<Box<dyn std::error::Error>>> From<E> for Falla {
    /// Todo error que no es del caso de uso cuenta como otra falla.
    fn from(e: E) -> Self {
        Self::Otra(e.into())
    }
}

/// Lee los argumentos y la base, arma el servicio de mensajería como `apps/api` y registra el mensaje.
#[tokio::main]
async fn main() -> ExitCode {
    match registrar().await {
        Ok(salida) => {
            println!("{salida}");
            ExitCode::SUCCESS
        }
        Err(Falla::Rechazado(e)) => {
            eprintln!("recibir_mensaje: el caso de uso lo rechazó: {e}");
            ExitCode::from(1)
        }
        Err(Falla::Otra(e)) => {
            eprintln!("recibir_mensaje: {e}");
            ExitCode::from(2)
        }
    }
}

/// ¿La URL de la base apunta a esta máquina? Mira el servidor que sigue a la `@` (o al `//` si no hay usuario).
fn es_local(url: &str) -> bool {
    let resto = url.split_once("://").map_or(url, |(_, r)| r);
    let servidor = resto.rsplit_once('@').map_or(resto, |(_, s)| s);
    let host = servidor.split(['/', ':', '?']).next().unwrap_or("");
    matches!(host, "127.0.0.1" | "localhost")
}

/// Lo que hace `main`: devuelve la respuesta ya en JSON o el motivo del fallo.
async fn registrar() -> Result<String, Falla> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 4 {
        return Err(
            "uso: recibir_mensaje <empresa> <numero> <telefono_contacto> <id_externo> [texto] [tema]".into(),
        );
    }
    let empresa = EmpresaId::desde(Uuid::parse_str(&args[0])?);
    let numero = CanalId::desde(Uuid::parse_str(&args[1])?);
    let url = std::env::var("DATABASE_URL")?;
    if !es_local(&url) {
        return Err("solo corre contra una base en 127.0.0.1 o localhost".into());
    }
    let pool = plataforma::bd::conectar(&url, 2).await?;
    let empresas = Arc::new(ServicioConsultasEmpresas::nuevo(LecturaEmpresasPg::nuevo(
        pool.clone(),
    )));
    let (contactos, _) = crm_api::servicios_de_contactos(&pool, &empresas);
    let servicio = crm_api::encolador_de_plantillas(&pool, &empresas, &contactos);
    let r = servicio
        .recibir_mensaje(
            empresa,
            numero,
            EntranteDeContacto {
                telefono_contacto: args[2].clone(),
                tema: args.get(5).cloned(),
                tipo: "texto".into(),
                contenido: Some(args.get(4).cloned().unwrap_or_else(|| "Hola".into())),
                id_externo: args[3].clone(),
                enviado_en: None,
            },
        )
        .await
        .map_err(|e| match e {
            // Una falla de la base no es un rechazo del caso de uso: se nota como falla.
            ErrorChats::Almacen(a) => Falla::Otra(a.to_string().into()),
            otro => Falla::Rechazado(otro),
        })?;
    Ok(json!({
        "conversacion_id": r.conversacion.valor(), "mensaje_id": r.mensaje.valor(),
        "duplicado": r.duplicado, "chat_nuevo": r.chat_nuevo,
    })
    .to_string())
}
