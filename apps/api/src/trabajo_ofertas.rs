//! Lanza el trabajo que vence las ofertas de la lista de espera (spec 020, 020-E12): [`crate::eventos::trabajo_de_ofertas`]
//! movido por el trabajador supervisado de [`crate::trabajador_publicaciones`], con apagado ordenado. Se apaga por entorno
//! (`CRM_OFERTAS_ENCENDIDO`, ver [`plataforma::config::Ofertas`]).

use crate::eventos::trabajo_de_ofertas;
use crate::trabajador_publicaciones::{ConfigTrabajador, lanzar};
use plataforma::config::Ofertas;
use sqlx::PgPool;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tokio::task::JoinHandle;

/// Pasadas seguidas por vuelta mientras sigan haciendo ofertas (cada una revisa hasta `FECHAS_POR_PASADA` fechas).
const PASADAS_POR_VUELTA: u16 = 10;
/// Espera tras el primer error de la base; se duplica en cada error seguido.
const ESPERA_TRAS_ERROR: Duration = Duration::from_secs(5);
/// Tope de esa espera.
const ESPERA_MAXIMA: Duration = Duration::from_secs(300);

/// Lanza el trabajador de ofertas si está encendido y devuelve su `JoinHandle` para esperarlo al apagar; apagado, `None`.
/// Cada pasada deja en las trazas las fechas que no pudo atender (empresa suspendida, conflicto), sin frenar a las demás.
pub fn trabajador_de_ofertas(
    pool: &PgPool,
    config: Ofertas,
    apagado: watch::Receiver<bool>,
) -> Option<JoinHandle<()>> {
    if !config.encendido {
        return None;
    }
    let trabajo = Arc::new(trabajo_de_ofertas(pool));
    let accion = move || {
        let trabajo = Arc::clone(&trabajo);
        async move {
            let pasada = trabajo.pasada().await?;
            for (fecha, error) in &pasada.fallidas {
                tracing::warn!(empresa = %fecha.empresa.valor(), fecha = %fecha.fecha.valor(), error = %error, "no se pudo vencer las ofertas de una fecha");
            }
            Ok(pasada)
        }
    };
    Some(lanzar(
        accion,
        ConfigTrabajador {
            nombre: "ofertas",
            intervalo: config.intervalo,
            por_vuelta: PASADAS_POR_VUELTA,
            espera_tras_error: ESPERA_TRAS_ERROR,
            espera_maxima: ESPERA_MAXIMA,
        },
        apagado,
    ))
}
