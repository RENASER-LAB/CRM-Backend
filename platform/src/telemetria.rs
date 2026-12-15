//! Trazas del servicio. Nunca se registran secretos, tokens ni datos personales completos.

use std::io::IsTerminal;
use tracing_subscriber::EnvFilter;

/// Enciende las trazas. El nivel sale de `RUST_LOG` (por defecto `info`); con `CRM_TRAZAS=json` salen en JSON. Solo
/// hay colores si la salida es una terminal: en un archivo o en Docker ensuciarían el registro.
pub fn iniciar() {
    let filtro = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn"));
    let base = tracing_subscriber::fmt()
        .with_env_filter(filtro)
        .with_target(false)
        .with_ansi(std::io::stdout().is_terminal());
    if std::env::var("CRM_TRAZAS").is_ok_and(|v| v == "json") {
        base.json().init();
    } else {
        base.init();
    }
}
