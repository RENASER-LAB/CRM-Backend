//! Arranque del servicio: configuración, trazas, base, migraciones y servidor con apagado ordenado.

use plataforma::config::Config;
use plataforma::{bd, http, telemetria};
use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    telemetria::iniciar();
    match arrancar().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!(error = %e, "el servicio no pudo arrancar o se detuvo con un error");
            ExitCode::FAILURE
        }
    }
}

/// Lee la configuración, conecta con [`bd::conectar`], migra con [`crm_api::migrar`] y sirve
/// [`crm_api::aplicacion`] hasta recibir [`http::senal_de_apagado`].
async fn arrancar() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::desde_entorno()?;
    let pool = bd::conectar(&config.url_bd, config.max_conexiones).await?;
    crm_api::migrar(&pool).await?;
    let app = crm_api::aplicacion(pool.clone(), config.tiempo_pedido);
    let escucha = tokio::net::TcpListener::bind(config.direccion).await?;
    tracing::info!(direccion = %config.direccion, "crm-backend escuchando");
    axum::serve(escucha, app)
        .with_graceful_shutdown(http::senal_de_apagado())
        .await?;
    pool.close().await;
    tracing::info!("crm-backend apagado");
    Ok(())
}
