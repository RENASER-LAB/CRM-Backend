//! Deja lista la sesión de ChatGPT de una conexión de IA. Lo corre una persona, a mano; el servicio nunca abre un inicio
//! de sesión (`SesionesChatgpt` usa `allow_device_flow = false`).
//!
//! Uso: `cargo run -p ia-outbound --example conectar_chatgpt -- <directorio_de_sesiones> <referencia_secreto>`
//!
//! Abre el navegador (o, sin pantalla, pide un código de dispositivo) con `Authenticator::sign_in`
//! (rig-core 0.47.2, `src/providers/chatgpt/auth/native.rs:211`) y guarda `chatgpt.json` en
//! `<directorio_de_sesiones>/<referencia_secreto>/`, la misma carpeta que lee [`ia_outbound::SesionesChatgpt`]. No imprime
//! el token. La carpeta queda legible solo por su dueño (`FileTokenStore`, `src/providers/auth/store.rs:152-157`).

use rig_core::catalog::Transport;
use rig_core::providers::auth::{DeviceCodeHandler, FileTokenStore};
use rig_core::providers::chatgpt::auth::{AuthSource, Authenticator, SignInMethod, SignInPrompt};

/// Lee los dos argumentos, abre el inicio de sesión y avisa si quedó guardada. Relacionado con [`ia_outbound::SesionesChatgpt`],
/// que después lee lo guardado.
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (Some(directorio), Some(referencia)) = (args.next(), args.next()) else {
        return Err("uso: conectar_chatgpt <directorio_de_sesiones> <referencia_secreto>".into());
    };
    if referencia.is_empty() || referencia.contains(['/', '\\']) || referencia.starts_with("..") {
        return Err("la referencia debe ser un nombre simple, sin rutas".into());
    }
    let http = Transport::default()
        .shared()
        .ok_or("esta compilación de Rig no trae cliente HTTP")?;
    let almacen = FileTokenStore::new(std::path::Path::new(&directorio).join(&referencia));
    let autenticador = Authenticator::new(AuthSource::OAuth, almacen, DeviceCodeHandler::default(), true);
    autenticador
        .sign_in(&http, SignInMethod::detect(false), |aviso| match aviso {
            SignInPrompt::Browser(pagina) => println!("Autoriza en el navegador: {}", pagina.authorize_url),
            SignInPrompt::BrowserUnavailable(motivo) => {
                println!("No se pudo abrir el navegador ({motivo}); sigue el código de dispositivo.");
            }
        })
        .await?;
    println!("Sesión de ChatGPT guardada para la conexión {referencia}.");
    Ok(())
}
