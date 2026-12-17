//! Un contacto escribe a un número de WhatsApp: registra su mensaje con el caso de uso `RecibirMensajes`, igual que lo hará la
//! conexión con WhatsApp cuando se escriba. No tiene ruta HTTP, así que el E2E (`scripts/e2e.sh`) y los datos de demo
//! (`scripts/datos-demo.sh`) abren sus chats con este ejecutable, contra la base de prueba o de desarrollo y nunca contra producción.
//!
//! Uso: `DATABASE_URL=… recibir_mensaje <empresa> <numero> <telefono_contacto> <id_externo> [texto] [tema]`, donde `<numero>` es el id
//! del canal del número. Escribe en la salida estándar `{"conversacion_id","mensaje_id","duplicado","chat_nuevo"}` y sale con 0; si el
//! caso de uso lo rechaza, explica por qué en la salida de errores y sale con 1. Repetir el mismo `id_externo` no duplica nada.
//! Relacionado con `crm_api::encolador_de_plantillas` (el servicio de mensajería que arma).

use conversaciones_application::{EntranteDeContacto, RecibirMensajes};
use empresas_application::ServicioConsultasEmpresas;
use empresas_outbound::LecturaEmpresasPg;
use kernel::{CanalId, EmpresaId};
use serde_json::json;
use std::process::ExitCode;
use std::sync::Arc;
use uuid::Uuid;

/// Lee los argumentos y la base, arma el servicio de mensajería como `apps/api` y registra el mensaje.
#[tokio::main]
async fn main() -> ExitCode {
    match registrar().await {
        Ok(salida) => {
            println!("{salida}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("recibir_mensaje: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Lo que hace `main`: devuelve la respuesta ya en JSON o el motivo del fallo.
async fn registrar() -> Result<String, Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 4 {
        return Err(
            "uso: recibir_mensaje <empresa> <numero> <telefono_contacto> <id_externo> [texto] [tema]".into(),
        );
    }
    let empresa = EmpresaId::desde(Uuid::parse_str(&args[0])?);
    let numero = CanalId::desde(Uuid::parse_str(&args[1])?);
    let url = std::env::var("DATABASE_URL")?;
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
        .await?;
    Ok(json!({
        "conversacion_id": r.conversacion.valor(), "mensaje_id": r.mensaje.valor(),
        "duplicado": r.duplicado, "chat_nuevo": r.chat_nuevo,
    })
    .to_string())
}
