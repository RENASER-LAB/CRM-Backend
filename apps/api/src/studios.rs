//! Compone Studios (spec 041): arma los comandos y las consultas sobre el pool, la API de empresas y la de usuarios (las marcas
//! que se ven), y el trabajador supervisado que produce los videos. El armado de los tres pasos lentos (transcribir, planear y
//! montar) está en UN solo lugar, [`pasos_de_produccion`]: hoy devuelve [`PasosSinConectar`] y la pieza T2 (Whisper, el agente
//! sobre `ia-api` y FFmpeg) lo reemplaza sin tocar nada más. Con `CRM_STUDIOS_ENCENDIDO` apagado (por defecto) no hay trabajador:
//! los pedidos se aceptan y esperan en la cola.

use crate::trabajador_publicaciones::{ConfigTrabajador, lanzar};
use crate::{ConsultasDeEmpresas, personas_con_marcas};
use empresas_application::{ServicioConsultasEmpresas, ServicioConsultasMarcas};
use empresas_outbound::{LecturaEmpresasPg, LecturaMarcasPg};
use plataforma::config::Studios;
use sqlx::PgPool;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use studios_application::ports::inbound::{ComandosStudios, ConsultasStudios};
use studios_application::ports::outbound::{
    Encargo, ErrorPaso, MaterialParaMontar, Montador, NuevoId, Planificador, PropuestaPlan, Reloj, Transcriptor,
    VideoMontado, ControlCalidad,
};
use studios_application::use_cases::{Limites, Procesador, ServicioComandos, ServicioConsultas};
use studios_domain::{Formato, Palabra, PlanEdicion};
use studios_outbound::{
    CarpetasDisco, ColaProduccionesPg, EmpresasActivas, EscrituraProduccionesPg, LecturaStudiosPg, MarcasDeEmpresas,
    MarcasVisiblesDeUsuarios, MaterialesPg, PerfilesPg, PlanesPg,
};
use time::OffsetDateTime;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use uuid::Uuid;

/// Espera tras el primer error de la cola del trabajador y su tope (igual que los otros trabajadores).
const ESPERA_TRAS_ERROR: Duration = Duration::from_secs(1);
const ESPERA_MAXIMA: Duration = Duration::from_secs(60);

/// La hora y los ids del sistema: el reloj de verdad y UUID v7.
#[derive(Clone, Copy)]
pub struct EntornoStudios;

impl Reloj for EntornoStudios {
    /// Ahora, en UTC.
    fn ahora(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }
}

impl NuevoId for EntornoStudios {
    /// Un UUID v7 nuevo (todo id del proyecto lo es).
    fn nuevo(&self) -> Uuid {
        Uuid::now_v7()
    }
}

/// Los tres pasos lentos todavía sin conectar: responden «falló un servicio» y no tocan nada. La pieza T2 los reemplaza en
/// [`pasos_de_produccion`] por Whisper, el agente sobre `ia-api` y FFmpeg.
#[derive(Clone, Copy)]
pub struct PasosSinConectar;

impl Transcriptor for PasosSinConectar {
    /// Sin Whisper conectado: siempre falla con [`ErrorPaso::Servicio`].
    async fn transcribir(&self, _: &Path) -> Result<Vec<Palabra>, ErrorPaso> {
        Err(ErrorPaso::Servicio)
    }
}

impl Planificador for PasosSinConectar {
    /// Sin agente conectado: siempre falla con [`ErrorPaso::Servicio`].
    async fn planear(&self, _: &Encargo) -> Result<PropuestaPlan, ErrorPaso> {
        Err(ErrorPaso::Servicio)
    }
}

impl Montador for PasosSinConectar {
    /// Sin FFmpeg conectado: no se puede medir, así que no se registra material.
    async fn medir(&self, _: &Path) -> Result<(String, u32), ErrorPaso> {
        Err(ErrorPaso::Servicio)
    }

    /// Sin FFmpeg conectado: no monta.
    async fn montar(&self, _: &PlanEdicion, _: Formato, _: &[MaterialParaMontar], _: &Path) -> Result<VideoMontado, ErrorPaso> {
        Err(ErrorPaso::Servicio)
    }

    /// Sin FFmpeg conectado: no controla.
    async fn controlar(&self, _: &VideoMontado, _: &PlanEdicion, _: Formato) -> Result<ControlCalidad, ErrorPaso> {
        Err(ErrorPaso::Servicio)
    }
}

/// EL lugar donde se conectan los tres adaptadores de T2 (transcripción, agente y montaje): hoy, [`PasosSinConectar`].
/// Lo usan los comandos (para medir un material) y el trabajador.
pub fn pasos_de_produccion(_config: &Studios) -> PasosSinConectar {
    PasosSinConectar
}

/// Las carpetas de entrada y de salida del disco, de la configuración.
fn carpetas(config: &Studios) -> CarpetasDisco {
    CarpetasDisco::nuevo(config.dir_entrada.clone(), config.dir_salida.clone())
}

/// La API de empresas sobre el pool, para saber si una empresa y una marca existen y están activas.
fn empresas_activas(pool: &PgPool) -> EmpresasActivas<ServicioConsultasEmpresas<LecturaEmpresasPg>> {
    EmpresasActivas(ServicioConsultasEmpresas::nuevo(LecturaEmpresasPg::nuevo(pool.clone())))
}

/// Arma los dos lados de Studios (comandos y consultas) sobre el pool: lo que [`crate::aplicacion_entera`] monta en sus rutas.
pub fn servicios_de_studios(
    pool: &PgPool,
    empresas: &Arc<ConsultasDeEmpresas>,
    config: &Studios,
) -> (Arc<impl ComandosStudios + 'static>, Arc<impl ConsultasStudios + 'static>) {
    let visibles = || MarcasVisiblesDeUsuarios(personas_con_marcas(pool, empresas));
    let escritura = || EscrituraProduccionesPg::nuevo(pool.clone());
    let marcas = MarcasDeEmpresas(ServicioConsultasMarcas::nuevo(
        LecturaMarcasPg::nuevo(pool.clone()),
        LecturaEmpresasPg::nuevo(pool.clone()),
    ));
    let comandos = ServicioComandos::nuevo(
        empresas_activas(pool),
        marcas,
        visibles(),
        escritura(),
        MaterialesPg::nuevo(pool.clone()),
        PerfilesPg::nuevo(pool.clone()),
        carpetas(config),
        pasos_de_produccion(config),
        EntornoStudios,
    );
    let consultas = ServicioConsultas::nuevo(
        empresas_activas(pool),
        visibles(),
        LecturaStudiosPg::nuevo(pool.clone()),
        LecturaStudiosPg::nuevo(pool.clone()),
        LecturaStudiosPg::nuevo(pool.clone()),
        carpetas(config),
    );
    (Arc::new(comandos), Arc::new(consultas))
}

/// Los topes del procesador, de la configuración.
fn limites(config: &Studios) -> Limites {
    Limites {
        arriendo: config.arriendo,
        max_pasos: config.max_pasos,
        max_tiempo: config.tiempo_trabajo,
        espera_sin_ia: config.espera_sin_ia,
    }
}

/// Lanza el trabajador de Studios si está encendido y devuelve su `JoinHandle` para esperarlo al apagar; apagado, `None`. Arma
/// el [`Procesador`] con la cola y los repositorios de PostgreSQL, las carpetas y los pasos de [`pasos_de_produccion`]. Cada
/// vuelta toma hasta `producciones_por_vuelta` producciones seguidas con [`Procesador::procesar_siguiente`].
pub fn trabajador_de_studios(
    pool: &PgPool,
    config: &Studios,
    apagado: watch::Receiver<bool>,
) -> Option<JoinHandle<()>> {
    if !config.encendido {
        return None;
    }
    let pasos = pasos_de_produccion(config);
    let materiales = MaterialesPg::nuevo(pool.clone());
    let procesador = Arc::new(Procesador::nuevo(
        ColaProduccionesPg::nuevo(pool.clone()),
        materiales.clone(),
        materiales,
        PlanesPg::nuevo(pool.clone()),
        PerfilesPg::nuevo(pool.clone()),
        pasos,
        pasos,
        pasos,
        carpetas(config),
        EntornoStudios,
        limites(config),
    ));
    let accion = move || {
        let procesador = Arc::clone(&procesador);
        async move { procesador.procesar_siguiente().await }
    };
    Some(lanzar(
        accion,
        ConfigTrabajador {
            nombre: "studios",
            intervalo: config.intervalo,
            por_vuelta: config.producciones_por_vuelta,
            espera_tras_error: ESPERA_TRAS_ERROR,
            espera_maxima: ESPERA_MAXIMA,
        },
        apagado,
    ))
}
