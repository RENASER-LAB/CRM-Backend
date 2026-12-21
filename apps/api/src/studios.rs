//! Compone Studios (spec 041): arma los comandos y las consultas sobre el pool, la API de empresas y la de usuarios (las marcas
//! que se ven), y el trabajador supervisado que produce los videos. El armado de los tres pasos lentos (transcribir, planear y
//! montar) está en UN solo lugar, [`pasos_de_produccion`]: Whisper, el agente sobre `ia-api` y FFmpeg. Con `CRM_STUDIOS_ENCENDIDO` apagado (por defecto) no hay trabajador:
//! los pedidos se aceptan y esperan en la cola.

use crate::agente::{Ejecutor, ErrorAgente, ejecutor_de_ia};
use crate::trabajador_publicaciones::{ConfigTrabajador, lanzar};
use crate::{ConsultasDeEmpresas, personas_con_marcas};
use empresas_application::{ServicioConsultasEmpresas, ServicioConsultasMarcas};
use empresas_outbound::{LecturaEmpresasPg, LecturaMarcasPg};
use plataforma::config::{Agente, Studios};
use sqlx::PgPool;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use studios_application::ports::inbound::{ComandosStudios, ConsultasStudios};
use studios_application::ports::outbound::{
    ControlCalidad, ErrorPaso, MaterialParaMontar, Montador, NuevoId, Reloj, VideoMontado,
};
use studios_application::use_cases::{Limites, Procesador, ServicioComandos, ServicioConsultas};
use studios_domain::{Formato, PlanEdicion};
use studios_outbound::agente::{LimitesEntrada, PlanificadorIa};
use studios_outbound::montaje::{ConfigMontaje, MontadorFfmpeg};
use studios_outbound::transcripcion::{ConfigWhisper, TranscriptorWhisper};
use studios_outbound::{
    CarpetasDisco, ColaProduccionesPg, EmpresasActivas, EscrituraProduccionesPg, LecturaStudiosPg,
    MarcasDeEmpresas, MarcasVisiblesDeUsuarios, MaterialesPg, PerfilesPg, PlanesPg,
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

/// Por qué Studios no puede arrancar encendido: falta algo de su configuración o la IA no se pudo armar.
#[derive(Debug, thiserror::Error)]
pub enum ErrorArranqueStudios {
    #[error("falta la variable de entorno {0}")]
    Falta(&'static str),
    #[error("{0}")]
    Config(String),
    #[error("la IA de Studios: {0}")]
    Ia(#[from] ErrorAgente),
}

/// Los tres pasos lentos reales: Whisper, el agente sobre `ia-api` y FFmpeg.
pub struct PasosDeProduccion {
    pub transcriptor: TranscriptorWhisper,
    pub planificador: PlanificadorIa<Ejecutor>,
    pub montador: MontadorFfmpeg,
}

/// El montador sobre FFmpeg con la configuración de Studios. Lo usan los comandos (medir un material) y [`pasos_de_produccion`].
pub fn montador_de_produccion(config: &Studios) -> MontadorFfmpeg {
    MontadorFfmpeg::nuevo(ConfigMontaje {
        ffmpeg: config.ffmpeg.clone(),
        ffprobe: config.ffprobe.clone(),
        fuente: config.fuente.clone(),
        tiempo_medir: config.tiempo_medir,
        tiempo_montaje: config.tiempo_montaje,
        montajes_a_la_vez: config.montajes_a_la_vez,
    })
}

/// El montador de los pedidos HTTP (registrar un material lo mide en el mismo pedido). Con Studios apagado no ejecuta nada
/// (FFmpeg no se lanza: responde «servicio no disponible»), y su tiempo de medir nunca pasa el del pedido HTTP: más allá, la
/// capa de `plataforma` ya cortó el pedido y el cliente vería un 504 sin explicación. Un video que no se mide a tiempo se
/// rechaza con un mensaje claro; el límite práctico es lo que FFmpeg alcanza a leer y calcular en `tiempo_pedido`.
#[derive(Clone)]
pub struct MontadorDePedidos {
    encendido: bool,
    real: MontadorFfmpeg,
}

impl Montador for MontadorDePedidos {
    /// Mide con FFmpeg solo si Studios está encendido; apagado, `ErrorPaso::Servicio` sin lanzar ningún programa.
    async fn medir(&self, video: &Path) -> Result<(String, u32), ErrorPaso> {
        if !self.encendido {
            return Err(ErrorPaso::Servicio);
        }
        self.real.medir(video).await
    }

    /// Los pedidos HTTP no montan: lo hace el trabajador.
    async fn montar(
        &self,
        _: &PlanEdicion,
        _: Formato,
        _: &[MaterialParaMontar],
        _: &Path,
    ) -> Result<VideoMontado, ErrorPaso> {
        Err(ErrorPaso::Servicio)
    }

    /// Los pedidos HTTP no controlan: lo hace el trabajador.
    async fn controlar(
        &self,
        _: &VideoMontado,
        _: &PlanEdicion,
        _: Formato,
    ) -> Result<ControlCalidad, ErrorPaso> {
        Err(ErrorPaso::Servicio)
    }
}

/// El montador que usan los comandos HTTP: ver [`MontadorDePedidos`].
pub fn montador_de_pedidos(config: &Studios, tiempo_pedido: Duration) -> MontadorDePedidos {
    let mut para_pedidos = config.clone();
    para_pedidos.tiempo_medir = config
        .tiempo_medir
        .min(tiempo_pedido.saturating_sub(Duration::from_secs(1)));
    MontadorDePedidos {
        encendido: config.encendido,
        real: montador_de_produccion(&para_pedidos),
    }
}

/// EL lugar donde se conectan los tres pasos lentos: Whisper (intérprete y script de la configuración), el planificador con el
/// ejecutor de IA que ya arma `agente.rs` (el mismo armado, sin copiarlo) y FFmpeg. Comprueba que el arriendo de la cola cubra el
/// paso más largo, también el de texto de la IA; falla diciendo qué falta. Solo se llama con Studios encendido.
pub fn pasos_de_produccion(
    pool: &PgPool,
    studios: &Studios,
    agente: &Agente,
) -> Result<PasosDeProduccion, ErrorArranqueStudios> {
    let interprete = studios
        .whisper_interprete
        .clone()
        .ok_or(ErrorArranqueStudios::Falta("CRM_STUDIOS_WHISPER_PYTHON"))?;
    let script = studios
        .whisper_script
        .clone()
        .ok_or(ErrorArranqueStudios::Falta("CRM_STUDIOS_WHISPER_SCRIPT"))?;
    if studios.arriendo < agente.tiempo_texto + Duration::from_secs(60) {
        return Err(ErrorArranqueStudios::Config(format!(
            "CRM_STUDIOS_ARRIENDO_S ({} s) no cubre el tiempo de texto de la IA ({} s) más un minuto",
            studios.arriendo.as_secs(),
            agente.tiempo_texto.as_secs()
        )));
    }
    Ok(PasosDeProduccion {
        transcriptor: TranscriptorWhisper::nuevo(ConfigWhisper {
            interprete,
            script,
            carpeta_trabajo: studios.dir_trabajo.clone(),
            tiempo: studios.tiempo_whisper,
        }),
        planificador: PlanificadorIa::nuevo(ejecutor_de_ia(pool, agente)?, LimitesEntrada::default()),
        montador: montador_de_produccion(studios),
    })
}

/// Las carpetas de entrada y de salida del disco, de la configuración.
fn carpetas(config: &Studios) -> CarpetasDisco {
    CarpetasDisco::nuevo(config.dir_entrada.clone(), config.dir_salida.clone())
}

/// La API de empresas sobre el pool, para saber si una empresa y una marca existen y están activas.
fn empresas_activas(pool: &PgPool) -> EmpresasActivas<ServicioConsultasEmpresas<LecturaEmpresasPg>> {
    EmpresasActivas(ServicioConsultasEmpresas::nuevo(LecturaEmpresasPg::nuevo(
        pool.clone(),
    )))
}

/// Arma los dos lados de Studios (comandos y consultas) sobre el pool: lo que [`crate::aplicacion_con_studios`] monta en sus rutas.
pub fn servicios_de_studios(
    pool: &PgPool,
    empresas: &Arc<ConsultasDeEmpresas>,
    config: &Studios,
    tiempo_pedido: Duration,
) -> (
    Arc<impl ComandosStudios + 'static>,
    Arc<impl ConsultasStudios + 'static>,
) {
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
        montador_de_pedidos(config, tiempo_pedido),
        EntornoStudios,
    );
    let consultas = ServicioConsultas::nuevo(
        empresas_activas(pool),
        MarcasDeEmpresas(ServicioConsultasMarcas::nuevo(
            LecturaMarcasPg::nuevo(pool.clone()),
            LecturaEmpresasPg::nuevo(pool.clone()),
        )),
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

/// Lanza el trabajador de Studios si está encendido y devuelve su `JoinHandle` para esperarlo al apagar; apagado, `None` (no
/// se arma nada ni se exige Whisper). Arma el [`Procesador`] con la cola y los repositorios de PostgreSQL, las carpetas y los
/// pasos de [`pasos_de_produccion`]. Cada vuelta toma hasta `producciones_por_vuelta` producciones con
/// [`Procesador::procesar_siguiente`]. Falla, y el servicio no arranca, si falta algo de la configuración.
pub fn trabajador_de_studios(
    pool: &PgPool,
    studios: &Studios,
    agente: &Agente,
    apagado: watch::Receiver<bool>,
) -> Result<Option<JoinHandle<()>>, ErrorArranqueStudios> {
    if !studios.encendido {
        return Ok(None);
    }
    let pasos = pasos_de_produccion(pool, studios, agente)?;
    let materiales = MaterialesPg::nuevo(pool.clone());
    let procesador = Arc::new(Procesador::nuevo(
        ColaProduccionesPg::nuevo(pool.clone()),
        materiales.clone(),
        materiales,
        PlanesPg::nuevo(pool.clone()),
        PerfilesPg::nuevo(pool.clone()),
        pasos.transcriptor,
        pasos.planificador,
        pasos.montador,
        carpetas(studios),
        EntornoStudios,
        limites(studios),
    ));
    let accion = move || {
        let procesador = Arc::clone(&procesador);
        async move { procesador.procesar_siguiente().await }
    };
    Ok(Some(lanzar(
        accion,
        ConfigTrabajador {
            nombre: "studios",
            intervalo: studios.intervalo,
            por_vuelta: studios.producciones_por_vuelta,
            espera_tras_error: ESPERA_TRAS_ERROR,
            espera_maxima: ESPERA_MAXIMA,
        },
        apagado,
    )))
}
