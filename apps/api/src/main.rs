//! Arranque del servicio: configuración, trazas, base, migraciones y servidor con apagado ordenado.

use crm_api::TOPE_APAGADO;
use plataforma::config::Config;
use plataforma::{bd, http, telemetria};
use std::future::IntoFuture;
use std::process::ExitCode;
use std::sync::Arc;
use tokio::sync::watch;
use tokio::task::JoinHandle;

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

/// Lee la configuración (y valida la del correo antes de tocar la base), migra con el usuario dueño si hay
/// `DATABASE_URL_MIGRACIONES`, conecta la app con [`bd::conectar`], lanza el trabajador de correo y la tarea de roles base
/// ([`crm_api::completar_roles_cada`]) y sirve [`crm_api::aplicacion`] hasta [`http::senal_de_apagado`] o hasta que el
/// servidor termine por su cuenta. En los dos casos avisa el apagado a las tareas y espera a los pedidos, al trabajador de
/// correo y a la tarea de roles juntos, con un solo tope: [`TOPE_APAGADO`].
async fn arrancar() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::desde_entorno()?;
    let correo = crm_api::config_correo(&config.smtp)?;
    // El agente de publicaciones (spec 012) se valida también antes de migrar; apagado por defecto.
    let agente = crm_api::config_agente(&config.agente)?;
    // Publicar lo aprobado (spec 023): solo el simulador local o en pausa; también se valida antes de migrar.
    let salidas = crm_api::config_salidas(&config.publicar)?;
    match &config.url_migraciones {
        Some(url) => {
            let dueno = bd::conectar_para_migrar(url).await?;
            crm_api::migrar(&dueno).await?;
            dueno.close().await;
        }
        None => tracing::warn!("sin DATABASE_URL_MIGRACIONES: no se corren las migraciones"),
    }
    let pool = bd::conectar(&config.url_bd, config.max_conexiones).await?;
    let (avisar, aviso) = watch::channel(false);
    // Quinta tarea: el trabajador de la cola de salida de la spec 024 (recupera registros a medias), si está encendido.
    let (app, salida) = crm_api::aplicacion_con_studios(
        pool.clone(),
        config.tiempo_pedido,
        config.keycloak.clone(),
        Some(config.agente.dir_archivos.clone()),
        config.invitaciones.clone(),
        (&config.captacion, &config.origenes_cors),
        Some(aviso.clone()),
        config.studios.clone(),
    )?;
    let escucha = tokio::net::TcpListener::bind(config.direccion).await?;
    tracing::info!(direccion = %config.direccion, modo_correo = ?correo.modo(), agente_encendido = agente.encendido(), ofertas_encendido = config.ofertas.encendido, publicar = ?config.publicar.modo, "crm-backend escuchando");

    let avisar = Arc::new(avisar);
    let trabajador = crm_api::trabajador_de_correo(pool.clone(), &correo, aviso.clone())?;
    // Tercera tarea en segundo plano: el trabajador del agente de publicaciones, solo si está encendido (spec 012, T9).
    let publicaciones = crm_api::trabajador_de_publicaciones(&pool, &agente, aviso.clone())?;
    // Cuarta: el trabajo que vence las ofertas de la lista de espera y ofrece al siguiente (spec 020), si está encendido.
    let ofertas = crm_api::trabajador_de_ofertas(&pool, config.ofertas, aviso.clone());
    // Sexta: el trabajador que publica lo aprobado en el simulador, solo en modo `simulado` (spec 023).
    let salidas = crm_api::trabajador_de_salidas(&pool, &salidas, aviso.clone());
    // Séptima: el trabajador que calcula los vectores de los documentos de la IA (spec 025), encendido por defecto.
    let vectores = crm_api::documentos::trabajador_de_vectores(&pool, &config.embeddings, aviso.clone())?;
    // Octava: el trabajador de Studios (spec 041, apagado por defecto): produce los videos de la cola.
    let studios = crm_api::trabajador_de_studios(&pool, &config.studios, &config.agente, aviso.clone())?;
    let al_recibir_la_senal = Arc::clone(&avisar);
    tokio::spawn(async move {
        http::senal_de_apagado().await;
        let _ = al_recibir_la_senal.send(true);
    });
    // Segunda tarea en segundo plano: al arrancar y cada cierto tiempo completa, por las API de los módulos, los roles base
    // que falten (spec 007). Se apaga con el mismo aviso.
    let roles = crm_api::completar_roles_cada(pool.clone(), config.intervalo_roles_base, aviso.clone());
    let mut para_servidor = aviso.clone();
    let servidor = axum::serve(
        escucha,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        let _ = para_servidor.changed().await;
    })
    .into_future();
    // Pase lo que pase con el servidor (apagado pedido o error), las demás tareas se enteran: el aviso va siempre antes de
    // devolver su resultado.
    let servidor = async move {
        let resultado = servidor.await;
        let _ = avisar.send(true);
        resultado
    };
    // El tope corre desde el aviso: pedidos, envío en curso y vuelta de roles se esperan a la vez, no uno después del otro.
    let mut para_tope = aviso;
    let tope = async move {
        let _ = para_tope.changed().await;
        tokio::time::sleep(TOPE_APAGADO).await;
    };
    // Las tareas se esperan a la vez. Un fallo de una de las dos tareas en segundo plano (pánico o cancelación) se deja
    // en las trazas, no se ignora (ARCH-07).
    let servicio = async {
        let opcional = |tarea: Option<JoinHandle<()>>| async move {
            match tarea {
                Some(tarea) => tarea.await,
                None => Ok(()),
            }
        };
        let (servidor, roles, trabajador, publicaciones, ofertas, salida, salidas, vectores, studios) = tokio::join!(
            servidor,
            roles,
            trabajador,
            opcional(publicaciones),
            opcional(ofertas),
            opcional(salida),
            opcional(salidas),
            opcional(vectores),
            opcional(studios)
        );
        if let Err(e) = studios {
            tracing::error!(error = %e, "el trabajador de Studios terminó con error o pánico");
        }
        if let Err(e) = salida {
            tracing::error!(error = %e, "el trabajador de la cola de salida terminó con error o pánico");
        }
        if let Err(e) = ofertas {
            tracing::error!(error = %e, "el trabajador de ofertas terminó con error o pánico");
        }
        if let Err(e) = salidas {
            tracing::error!(error = %e, "el trabajador de salidas terminó con error o pánico");
        }
        if let Err(e) = vectores {
            tracing::error!(error = %e, "el trabajador de vectores terminó con error o pánico");
        }
        if let Err(e) = publicaciones {
            tracing::error!(error = %e, "el trabajador de publicaciones terminó con error o pánico");
        }
        if let Err(e) = roles {
            tracing::error!(error = %e, "la tarea de roles base terminó con error o pánico");
        }
        if let Err(e) = trabajador {
            tracing::error!(error = %e, "el trabajador de correo terminó con error o pánico");
        }
        servidor
    };
    let resultado = tokio::select! {
        servidor = servicio => servidor,
        () = tope => {
            tracing::warn!("pasó el tope de apagado: se cierra con trabajo sin terminar; un correo a medias vence su arriendo y se reintenta");
            Ok(())
        }
    };
    pool.close().await;
    tracing::info!("crm-backend apagado");
    Ok(resultado?)
}
