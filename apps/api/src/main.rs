//! Arranque del servicio: configuración, trazas, base, migraciones y servidor con apagado ordenado.

use plataforma::config::Config;
use plataforma::{bd, http, telemetria};
use std::future::IntoFuture;
use std::process::ExitCode;
use std::sync::Arc;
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

/// Cuánto se espera a que termine la tarea en segundo plano una vez dado el aviso de apagado.
const TOPE_TAREAS: Duration = Duration::from_secs(5);

/// Lee la configuración (y valida la del correo antes de tocar la base), migra con el usuario dueño si hay
/// `DATABASE_URL_MIGRACIONES`, conecta la app con [`bd::conectar`], lanza el trabajador de correo y sirve
/// [`crm_api::aplicacion`] hasta [`http::senal_de_apagado`], con tope [`TOPE_APAGADO`]. Junto al servidor corren el
/// trabajador de correo y [`crm_api::completar_roles_cada`], que se apagan con el mismo aviso.
async fn arrancar() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::desde_entorno()?;
    let correo = crm_api::config_correo(&config.smtp)?;
    match &config.url_migraciones {
        Some(url) => {
            let dueno = bd::conectar(url, 2).await?;
            crm_api::migrar(&dueno).await?;
            dueno.close().await;
        }
        None => tracing::warn!("sin DATABASE_URL_MIGRACIONES: no se corren las migraciones"),
    }
    let pool = bd::conectar(&config.url_bd, config.max_conexiones).await?;
    let app = crm_api::aplicacion(pool.clone(), config.tiempo_pedido, config.keycloak.clone())?;
    let escucha = tokio::net::TcpListener::bind(config.direccion).await?;
    tracing::info!(direccion = %config.direccion, modo_correo = ?correo.modo(), "crm-backend escuchando");

    let (avisar, aviso) = watch::channel(false);
    let trabajador = crm_api::trabajador_de_correo(pool.clone(), &correo, aviso.clone())?;
    let avisar = Arc::new(avisar);
    let desde_la_senal = Arc::clone(&avisar);
    tokio::spawn(async move {
        http::senal_de_apagado().await;
        let _ = desde_la_senal.send(true);
    });
    // Una sola tarea en segundo plano: al arrancar y cada cierto tiempo completa, por las API de los módulos, los roles
    // base que falten (spec 007). Se apaga con el mismo aviso.
    let roles = crm_api::completar_roles_cada(pool.clone(), config.intervalo_roles_base, aviso.clone());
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
    let fin = tokio::select! {
        resultado = servidor => resultado,
        () = tope => {
            tracing::warn!("pasó el tope de apagado: se cierra con pedidos sin terminar");
            Ok(())
        }
    };
    // Aunque el servidor haya terminado por un error, la tarea de roles se apaga y se espera (con tope) antes de cerrar.
    let _ = avisar.send(true);
    match tokio::time::timeout(TOPE_TAREAS, roles).await {
        Ok(Ok(())) => {}
        // La tarea terminó con un pánico (o la cancelaron): se deja constancia, no se ignora (ARCH-07).
        Ok(Err(e)) => tracing::error!(error = %e, "la tarea de roles base terminó con error o pánico"),
        Err(_) => tracing::warn!("la tarea de roles base no terminó a tiempo"),
    }
    if tokio::time::timeout(TOPE_APAGADO, trabajador).await.is_err() {
        tracing::warn!(
            "el trabajador de correo no terminó a tiempo: lo que quedó a medias vence su arriendo y se reintenta"
        );
    }
    fin?;
    pool.close().await;
    tracing::info!("crm-backend apagado");
    Ok(())
}
