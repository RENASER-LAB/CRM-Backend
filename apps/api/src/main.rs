//! Arranque del servicio: configuración, trazas, base, migraciones y servidor con apagado ordenado.

use plataforma::config::Config;
use plataforma::{bd, http, telemetria};
use std::future::IntoFuture;
use std::process::ExitCode;
use std::time::Duration;
use tokio::sync::watch;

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

/// Cuánto se espera a que terminen los pedidos en curso al apagar. Pasado ese tiempo, se apaga igual.
const TOPE_APAGADO: Duration = Duration::from_secs(20);

/// Lee la configuración, migra con el usuario dueño si hay `DATABASE_URL_MIGRACIONES`, conecta la app con
/// [`bd::conectar`] y sirve [`crm_api::aplicacion`] hasta [`http::senal_de_apagado`], con tope [`TOPE_APAGADO`].
async fn arrancar() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::desde_entorno()?;
    match &config.url_migraciones {
        Some(url) => {
            let dueno = bd::conectar(url, 2).await?;
            crm_api::migrar(&dueno).await?;
            dueno.close().await;
        }
        None => tracing::warn!("sin DATABASE_URL_MIGRACIONES: no se corren las migraciones"),
    }
    let pool = bd::conectar(&config.url_bd, config.max_conexiones).await?;
    let app = http::con_cors(
        crm_api::aplicacion(pool.clone(), config.tiempo_pedido, config.keycloak.clone())?,
        &config.origenes_cors,
    );
    let escucha = tokio::net::TcpListener::bind(config.direccion).await?;
    tracing::info!(direccion = %config.direccion, "crm-backend escuchando");

    let (avisar, aviso) = watch::channel(false);
    tokio::spawn(async move {
        http::senal_de_apagado().await;
        let _ = avisar.send(true);
    });
    let mut para_servidor = aviso.clone();
    let servidor = axum::serve(escucha, app)
        .with_graceful_shutdown(async move {
            let _ = para_servidor.changed().await;
        })
        .into_future();
    let mut para_tope = aviso;
    let tope = async move {
        let _ = para_tope.changed().await;
        tokio::time::sleep(TOPE_APAGADO).await;
    };
    tokio::select! {
        resultado = servidor => resultado?,
        () = tope => tracing::warn!("pasó el tope de apagado: se cierra con pedidos sin terminar"),
    }
    pool.close().await;
    tracing::info!("crm-backend apagado");
    Ok(())
}
