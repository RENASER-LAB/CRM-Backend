//! Aprobar y publicar (spec 023) en la raíz de composición: arma los comandos y las consultas de salida y el publicador sobre el
//! pool y las API de empresas, chats (canales) y usuarios (marcas visibles), y lanza su trabajador supervisado (ARCH-07) con el
//! mismo bucle que el del agente ([`crate::trabajador_publicaciones::lanzar`]). La red es SOLO el simulador local
//! ([`RedSimulada`]): no existe otro adaptador en esta fase y el modo en vivo no arranca (lo rechaza `plataforma::config`).

use crate::agente::EntornoDelSistema;
use crate::trabajador_publicaciones::{ConfigTrabajador, lanzar};
use crate::{
    ConsultaDeCanales, ConsultasDeEmpresas, PersonasConMarcas, consulta_de_canales,
    marcas_visibles_de_usuarios,
};
use empresas_application::ServicioConsultasEmpresas;
use empresas_outbound::LecturaEmpresasPg;
use plataforma::config::{ModoPublicar, Publicar};
use publicaciones_application::use_cases::{
    ConfigPublicador, DIAS_DE_MEDICION, ModoPublicacion, Publicador, ResultadoProcesar,
    ServicioConsultasSalida, ServicioSalida,
};
use publicaciones_domain::PoliticaDeReintento;
use publicaciones_outbound::{
    CanalesDeChats, ColaSalidasPg, EmpresasActivas, EscrituraSalidaPg, LecturaSalidasPg,
    MarcasVisiblesDeUsuarios, RedSimulada, fallas_desde_json,
};
use sqlx::PgPool;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tokio::task::JoinHandle;

/// La empresa por la API pública de empresas (estado y zona horaria).
type Empresas = EmpresasActivas<ServicioConsultasEmpresas<LecturaEmpresasPg>>;
/// Los canales del módulo de chats por su API pública.
type Canales = CanalesDeChats<ConsultaDeCanales>;

/// Los comandos de salida del servicio.
pub type ComandosDeSalida = ServicioSalida<
    EscrituraSalidaPg,
    Empresas,
    Canales,
    MarcasVisiblesDeUsuarios<PersonasConMarcas>,
    EntornoDelSistema,
>;
/// Las consultas de salida del servicio.
pub type ConsultasDeSalida =
    ServicioConsultasSalida<LecturaSalidasPg, Empresas, Canales, MarcasVisiblesDeUsuarios<PersonasConMarcas>>;
/// El publicador del servicio, sobre el simulador.
pub type PublicadorDelSistema = Publicador<ColaSalidasPg, RedSimulada, Canales, Empresas, EntornoDelSistema>;

/// Espera tras un error de la cola y tope de esa espera (y de la pausa tras un pánico).
const ESPERA_TRAS_ERROR: Duration = Duration::from_secs(5);
const ESPERA_MAXIMA: Duration = Duration::from_secs(300);

/// Por qué la configuración de publicar no sirve.
#[derive(Debug, thiserror::Error)]
pub enum ErrorSalidas {
    #[error("{0}")]
    Fallas(String),
    #[error("CRM_PUBLICAR_MAX_INTENTOS: {0}")]
    Politica(String),
}

/// La configuración de publicar ya validada: la del publicador, el descanso entre vueltas y el simulador con sus fallos.
#[derive(Clone)]
pub struct ConfigSalidas {
    publicador: ConfigPublicador,
    intervalo: Duration,
    red: RedSimulada,
}

impl ConfigSalidas {
    /// Si el trabajador publica (en el simulador).
    pub fn publica(&self) -> bool {
        self.publicador.modo == ModoPublicacion::Simulado
    }
}

/// Valida la configuración de publicar: los fallos simulados en JSON y la política de reintentos. `main` la llama antes de migrar.
pub fn config_salidas(p: &Publicar) -> Result<ConfigSalidas, ErrorSalidas> {
    let fallas = fallas_desde_json(&p.fallas_simuladas).map_err(ErrorSalidas::Fallas)?;
    let espera =
        time::Duration::try_from(p.espera_verificar).unwrap_or(PoliticaDeReintento::ESPERA_PARA_VERIFICAR);
    let politica = PoliticaDeReintento::nueva(p.max_intentos, espera)
        .map_err(|e| ErrorSalidas::Politica(e.to_string()))?;
    Ok(ConfigSalidas {
        publicador: ConfigPublicador {
            modo: match p.modo {
                ModoPublicar::Simulado => ModoPublicacion::Simulado,
                ModoPublicar::Pausado => ModoPublicacion::Pausado,
            },
            arriendo: p.arriendo,
            politica,
            por_vuelta: p.por_vuelta,
            dias_de_medicion: DIAS_DE_MEDICION,
        },
        intervalo: p.intervalo,
        red: RedSimulada::nueva(fallas, p.tiempo_red),
    })
}

/// La empresa por su API, sobre el pool.
fn empresas(pool: &PgPool) -> Empresas {
    EmpresasActivas(ServicioConsultasEmpresas::nuevo(LecturaEmpresasPg::nuevo(
        pool.clone(),
    )))
}

/// Los comandos y las consultas de salida, que [`crate::aplicacion`] monta en sus rutas.
pub fn servicios_de_salida(
    pool: &PgPool,
    consultas_empresas: &Arc<ConsultasDeEmpresas>,
) -> (Arc<ComandosDeSalida>, Arc<ConsultasDeSalida>) {
    (
        Arc::new(ServicioSalida::nuevo(
            EscrituraSalidaPg::nuevo(pool.clone()),
            empresas(pool),
            CanalesDeChats(consulta_de_canales(pool)),
            marcas_visibles_de_usuarios(pool, consultas_empresas),
            EntornoDelSistema,
        )),
        Arc::new(ServicioConsultasSalida::nuevo(
            LecturaSalidasPg::nuevo(pool.clone()),
            empresas(pool),
            CanalesDeChats(consulta_de_canales(pool)),
            marcas_visibles_de_usuarios(pool, consultas_empresas),
        )),
    )
}

/// El publicador sobre el pool y el simulador de la configuración. Las pruebas lo usan para correr una vuelta a mano.
pub fn publicador(pool: &PgPool, config: &ConfigSalidas) -> PublicadorDelSistema {
    Publicador::nuevo(
        ColaSalidasPg::nuevo(pool.clone()),
        config.red.clone(),
        CanalesDeChats(consulta_de_canales(pool)),
        empresas(pool),
        EntornoDelSistema,
        config.publicador,
    )
}

/// Lanza el trabajador de salidas si el modo es `simulado` (en pausa no hay trabajador y la cola se conserva). Cada vuelta es
/// [`Publicador::vuelta`]; el bucle supervisado descansa entre vueltas, espera más tras un error, se relanza tras un pánico y se
/// corta al apagar (el destino a medias queda con su arriendo y, al vencer, sin confirmar).
pub fn trabajador_de_salidas(
    pool: &PgPool,
    config: &ConfigSalidas,
    apagado: watch::Receiver<bool>,
) -> Option<JoinHandle<()>> {
    if !config.publica() {
        return None;
    }
    let publicador = Arc::new(publicador(pool, config));
    let accion = move || {
        let publicador = Arc::clone(&publicador);
        async move { publicador.vuelta().await.map(|()| ResultadoProcesar::SinTrabajo) }
    };
    Some(lanzar(
        accion,
        ConfigTrabajador {
            nombre: "salidas",
            intervalo: config.intervalo,
            por_vuelta: 1,
            espera_tras_error: ESPERA_TRAS_ERROR,
            espera_maxima: ESPERA_MAXIMA,
        },
        apagado,
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod pruebas {
    use super::*;

    /// Prepara el modo y los fallos que config_salidas entrega al simulador.
    fn publicar(modo: ModoPublicar, fallas: &str) -> Publicar {
        Publicar {
            modo,
            intervalo: Duration::from_millis(10),
            por_vuelta: 2,
            arriendo: Duration::from_secs(60),
            max_intentos: 3,
            espera_verificar: Duration::from_secs(300),
            tiempo_red: Duration::from_secs(5),
            fallas_simuladas: fallas.into(),
        }
    }

    // Aceptación: 023-R22, 023-R11
    #[tokio::test]
    async fn en_pausa_no_hay_trabajador_y_en_simulado_si() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://nadie@127.0.0.1:1/x")
            .unwrap();
        let (_avisar, aviso) = watch::channel(false);
        let pausado = config_salidas(&publicar(ModoPublicar::Pausado, "")).unwrap();
        assert!(!pausado.publica());
        assert!(trabajador_de_salidas(&pool, &pausado, aviso.clone()).is_none());
        let simulado = config_salidas(&publicar(ModoPublicar::Simulado, "")).unwrap();
        assert!(simulado.publica());
        let (avisar, aviso) = watch::channel(false);
        let tarea = trabajador_de_salidas(&pool, &simulado, aviso).unwrap();
        // Sin base, cada vuelta falla y espera más; al apagar, termina limpio.
        tokio::time::sleep(Duration::from_millis(50)).await;
        avisar.send(true).unwrap();
        tokio::time::timeout(Duration::from_secs(5), tarea)
            .await
            .unwrap()
            .unwrap();
    }

    #[test]
    fn unas_fallas_simuladas_mal_escritas_no_arrancan() {
        assert!(matches!(
            config_salidas(&publicar(ModoPublicar::Simulado, "{no es json")),
            Err(ErrorSalidas::Fallas(_))
        ));
    }
}
