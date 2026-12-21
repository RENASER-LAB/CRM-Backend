//! El agente de publicaciones en la raíz de composición (spec 012, T9): valida su configuración, arma el [`Procesador`] con los
//! adaptadores de cada módulo sobre UNA sola `PgPool` y lanza el trabajador supervisado ([`crate::trabajador_publicaciones`]).
//! Es el único lugar que conoce a la vez archivos, IA, empresas, usuarios y publicaciones: cada uno solo ve a los otros por su
//! API pública. Con `CRM_AGENTE_ENCENDIDO` apagado (por defecto) no se arma nada: ni el puente ni `render` hacen falta.

use crate::aviso_ia::AvisoACoordinacion;
use crate::trabajador_publicaciones::{ConfigTrabajador, lanzar};
use archivos_application::ServicioComandosArchivos;
use archivos_outbound::{AlmacenEnDisco, EscrituraArchivosPg};
use empresas_application::{ServicioConsultasEmpresas, ServicioConsultasMarcas};
use empresas_outbound::{LecturaEmpresasPg, LecturaMarcasPg};
use ia_application::{
    ConfigCola, EjecutorIa, ErrorConfigCola, MARGEN_DEL_ARRIENDO, ServicioBiblioteca, ServicioColaIa,
};
use ia_domain::{ErrorTopes, Topes as TopesIa};
use ia_outbound::{
    ErrorArmado, EscrituraBibliotecaPg, EscrituraConexionesPg, EscrituraEjecucionesPg, EscrituraTrabajosPg,
    LecturaBibliotecaPg, LecturaIaPg, PuenteImagen, RelojDelSistema, RigTexto, RolesPorApi, SesionesChatgpt,
    TurnosEnMemoria,
};
use kernel::ErrorAlmacen;
use notificaciones_application::ServicioComandosNotificaciones;
use notificaciones_outbound::EnviosPg;
use plataforma::cliente_http::{ClienteHttp, ErrorClienteHttp, TopesHttp};
use plataforma::config::Agente;
use publicaciones_application::ports::outbound::{NuevoId, Reloj};
use publicaciones_application::use_cases::{Procesador, Productor, Puertos, ResultadoProcesar, Topes};
use publicaciones_domain::{ErrorPublicacion, ReglaLaminas};
use publicaciones_outbound::{
    ActoresDeUsuarios, ColaPedidosIa, EmpresasActivas, EscrituraPublicacionesPg, FuentesDeBiblioteca,
    IaAdaptador, ImagenesEnArchivos, MarcasDeEmpresas, PromptsEmbebidos, ReglasRedPg, ReintentoRender,
    RenderHttp,
};
use sqlx::PgPool;
use std::num::{NonZeroU16, NonZeroU64};
use std::sync::Arc;
use std::time::Duration;
use time::OffsetDateTime;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use usuarios_application::ServicioConsultasUsuarios;
use usuarios_outbound::{EmpresasPorApi, LecturaUsuariosPg};
use uuid::Uuid;

/// Cuántas veces se retoma un trabajo cuyo trabajador se cayó antes de darlo por fallido.
const TOPE_DE_ABANDONOS: i16 = 3;
/// Cuántos pedidos a la vez acepta cada servicio propio (el puente es una sola cuenta; `render` dibuja de a poco).
const PEDIDOS_A_LA_VEZ: usize = 2;
/// Lo más grande que puede ser la respuesta del puente o de `render`: un PNG en base64 pesa unos MB.
const MAX_BYTES_RESPUESTA: usize = 32 * 1024 * 1024;
/// Si `render` está ocupado (503) se reintenta 3 veces, esperando 2 s, 4 s…
const REINTENTO_RENDER: ReintentoRender = ReintentoRender {
    intentos: 3,
    espera: Duration::from_secs(2),
};
/// Tras un error de la cola el trabajador espera 5 s, 10 s, 20 s… hasta 60 s.
const ESPERA_TRAS_ERROR: Duration = Duration::from_secs(5);
const ESPERA_MAXIMA: Duration = Duration::from_secs(60);

/// Por qué la configuración del agente no sirve o no se pudo armar.
#[derive(Debug, thiserror::Error)]
pub enum ErrorAgente {
    #[error("topes del trabajo: {0}")]
    Topes(#[from] ErrorTopes),
    #[error("{0}")]
    Cola(#[from] ErrorConfigCola),
    #[error("rango de láminas del carrusel: {0}")]
    Laminas(ErrorPublicacion),
    #[error("{0}")]
    Armado(#[from] ErrorArmado),
    #[error("cliente HTTP del agente: {0}")]
    Cliente(#[from] ErrorClienteHttp),
    #[error("los pasos de un trabajo no pueden ser cero")]
    PasosCero,
    #[error("el tope de bytes de un archivo no puede ser cero")]
    BytesCero,
    #[error("con el agente encendido falta el token del puente")]
    SinToken,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// La hora real y los ids nuevos para el arnés (ARCH-05: el dominio no los toma solo). Cumple [`Reloj`] y [`NuevoId`] de
/// `publicaciones-application`; lo usan `pedir_publicacion`, `procesar_siguiente` y `producir`.
#[derive(Debug, Clone, Copy, Default)]
pub struct EntornoDelSistema;

impl Reloj for EntornoDelSistema {
    /// La hora actual en UTC.
    fn ahora(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }
}

impl NuevoId for EntornoDelSistema {
    /// Un id nuevo UUID v7, como los que crea la base con `uuidv7()`: lleva la hora y se ordena por creación.
    fn nuevo(&self) -> Uuid {
        Uuid::now_v7()
    }
}

/// La configuración del agente ya validada: lo que se puede comprobar sin tocar la red ni la base. `main` la crea antes de
/// migrar con [`config_agente`]: si no sirve, el servicio no arranca.
#[derive(Debug, Clone)]
pub struct ConfigAgente {
    agente: Agente,
    topes: Topes,
    laminas: ReglaLaminas,
    cola: ConfigCola,
    max_bytes: NonZeroU64,
}

impl ConfigAgente {
    /// Si el trabajador está encendido.
    pub fn encendido(&self) -> bool {
        self.agente.encendido
    }
}

/// Lo más que puede durar un solo paso del trabajo: el mayor entre una llamada al puente, una de texto y las de `render` con
/// todos sus reintentos (cada intento puede tardar su tiempo máximo y entre uno y otro se espera 1×, 2×… la espera). Un paso
/// puede empezar justo en el límite de tiempo del trabajo y terminar así de tarde.
fn paso_mas_largo(agente: &Agente) -> Duration {
    let intentos = REINTENTO_RENDER.intentos.max(1);
    let esperas: u32 = (1..intentos).sum();
    let render = (agente.render_tiempo * intentos).saturating_add(REINTENTO_RENDER.espera * esperas);
    agente.puente_tiempo.max(agente.tiempo_texto).max(render)
}

/// Cuánto se arrienda un trabajo de la cola: su tiempo máximo, más **dos** pasos largos (el último paso, que puede empezar en
/// el límite, y la espera de turno de la conexión, que puede costar otro paso de otro trabajo) y el margen. Así otra
/// instancia no retoma un trabajo que sigue vivo. Lo usa [`config_agente`].
fn arriendo_del_trabajo(agente: &Agente) -> Duration {
    agente
        .tiempo_trabajo
        .saturating_add(paso_mas_largo(agente).saturating_mul(2))
        .saturating_add(MARGEN_DEL_ARRIENDO * 2)
}

/// Valida el bloque del agente: topes del trabajo, rango de láminas, tope de bytes y que el arriendo de la cola
/// ([`arriendo_del_trabajo`]) cubra el tiempo total de un trabajo, su último paso y un margen ([`ConfigCola::nueva`]), para que
/// otro trabajador no retome uno que sigue corriendo. No exige el token del puente: eso lo hace [`plataforma::config::Config`]
/// al leer, solo con el agente encendido.
pub fn config_agente(agente: &Agente) -> Result<ConfigAgente, ErrorAgente> {
    let pasos = NonZeroU16::new(agente.max_pasos).ok_or(ErrorAgente::PasosCero)?;
    let topes_ia = TopesIa::nuevos(pasos, agente.tiempo_trabajo, agente.max_imagenes)?;
    let arriendo = arriendo_del_trabajo(agente);
    Ok(ConfigAgente {
        topes: Topes {
            pasos: agente.max_pasos,
            imagenes: agente.max_imagenes,
            tiempo: agente.tiempo_trabajo,
        },
        laminas: ReglaLaminas::nueva(usize::from(agente.laminas_min), usize::from(agente.laminas_max))
            .map_err(ErrorAgente::Laminas)?,
        cola: ConfigCola::nueva(arriendo, &topes_ia, TOPE_DE_ABANDONOS)?,
        max_bytes: NonZeroU64::new(agente.max_bytes_archivo).ok_or(ErrorAgente::BytesCero)?,
        agente: agente.clone(),
    })
}

/// La configuración mínima que necesita [`crate::aplicacion`] para encolar pedidos: encolar no usa el arriendo ni los topes,
/// pero [`ServicioColaIa`] los pide al armarse. Son valores válidos de por sí; el trabajador usa los de [`config_agente`].
pub(crate) fn config_para_encolar() -> Result<ConfigCola, ErrorAgente> {
    let topes = TopesIa::nuevos(NonZeroU16::MIN, Duration::from_secs(1), 0)?;
    Ok(ConfigCola::nueva(
        MARGEN_DEL_ARRIENDO * 2,
        &topes,
        TOPE_DE_ABANDONOS,
    )?)
}

/// La cola de pedidos de publicaciones: `ia_trabajos` con su arriendo, detrás de [`ColaPedidosIa`]. La usan el caso de pedir
/// ([`crate::aplicacion`]) y el trabajador, cada uno con su instancia sobre el mismo pool.
pub(crate) fn cola_de_pedidos(
    pool: &PgPool,
    config: ConfigCola,
) -> ColaPedidosIa<ServicioColaIa<EscrituraTrabajosPg, EscrituraTrabajosPg, RelojDelSistema>> {
    ColaPedidosIa::nuevo(ServicioColaIa::nuevo(
        EscrituraTrabajosPg::nuevo(pool.clone()),
        EscrituraTrabajosPg::nuevo(pool.clone()),
        RelojDelSistema,
        config,
    ))
}

type ConsultasDeEmpresas = ServicioConsultasEmpresas<LecturaEmpresasPg>;
type ConsultasDeMarcas = ServicioConsultasMarcas<LecturaMarcasPg, LecturaEmpresasPg>;
type ConsultasDeUsuarios = ServicioConsultasUsuarios<LecturaUsuariosPg, EmpresasPorApi<ConsultasDeEmpresas>>;
pub(crate) type Ejecutor = EjecutorIa<
    LecturaIaPg,
    EscrituraConexionesPg,
    EscrituraEjecucionesPg,
    TurnosEnMemoria,
    RigTexto<SesionesChatgpt>,
    PuenteImagen,
    RelojDelSistema,
>;
type ArchivosDeImagenes =
    ImagenesEnArchivos<ServicioComandosArchivos<EscrituraArchivosPg, EscrituraArchivosPg, AlmacenEnDisco>>;
type Fuentes = FuentesDeBiblioteca<
    ServicioBiblioteca<LecturaBibliotecaPg, EscrituraBibliotecaPg, RolesPorApi<ConsultasDeUsuarios>>,
>;
type Arnes = Productor<
    EscrituraPublicacionesPg,
    ReglasRedPg,
    IaAdaptador<Ejecutor>,
    ArchivosDeImagenes,
    RenderHttp,
    PromptsEmbebidos,
    Fuentes,
    MarcasDeEmpresas<ConsultasDeMarcas>,
    EntornoDelSistema,
>;
type AvisoParaCoordinacion = AvisoACoordinacion<
    ConsultasDeEmpresas,
    ConsultasDeUsuarios,
    ServicioComandosNotificaciones<EnviosPg>,
    EntornoDelSistema,
>;
type ProcesadorDelAgente = Procesador<
    ColaPedidosIa<ServicioColaIa<EscrituraTrabajosPg, EscrituraTrabajosPg, RelojDelSistema>>,
    ActoresDeUsuarios<ConsultasDeUsuarios>,
    EmpresasActivas<ConsultasDeEmpresas>,
    AvisoParaCoordinacion,
    Arnes,
    EntornoDelSistema,
>;

/// Un cliente HTTP con los topes comunes de los servicios propios y el tiempo máximo que se le dé.
fn cliente(tiempo: Duration) -> Result<ClienteHttp, ErrorClienteHttp> {
    ClienteHttp::nuevo(TopesHttp {
        a_la_vez: PEDIDOS_A_LA_VEZ,
        tiempo,
        max_bytes: MAX_BYTES_RESPUESTA,
    })
}

/// El ejecutor de IA (texto con Rig y la sesión de ChatGPT, imágenes con el puente) sobre `pool`. Lo comparten el agente de
/// publicaciones ([`armar`]) y el planificador de Studios: un solo armado. Falla sin token del puente; no abre conexiones.
pub(crate) fn ejecutor_de_ia(pool: &PgPool, a: &Agente) -> Result<Ejecutor, ErrorAgente> {
    let token = a.puente_token.as_deref().ok_or(ErrorAgente::SinToken)?;
    let mut sesiones = SesionesChatgpt::nuevo(a.dir_sesiones.clone())?;
    if let Some(direccion) = &a.texto_url {
        // Solo pruebas locales y E2E: `config` ya comprobó que la dirección es de esta máquina.
        sesiones = sesiones.con_direccion(direccion);
    }
    Ok(EjecutorIa::nuevo(
        LecturaIaPg::nuevo(pool.clone()),
        EscrituraConexionesPg::nuevo(pool.clone()),
        EscrituraEjecucionesPg::nuevo(pool.clone()),
        TurnosEnMemoria::default(),
        RigTexto::nuevo(sesiones, a.tiempo_texto),
        PuenteImagen::nuevo(cliente(a.puente_tiempo)?, &a.puente_url, token)?,
        RelojDelSistema,
    ))
}

/// Arma el arnés completo sobre `pool`: el ejecutor de IA (texto con Rig y la sesión de ChatGPT, imágenes con el puente), los
/// archivos en disco, `render`, la biblioteca, las marcas y la cola. Cada módulo entra por su adaptador, que a su vez usa la
/// API pública del otro. Falla si falta el token o la dirección del puente no sirve; no abre ninguna conexión.
fn armar(pool: &PgPool, config: &ConfigAgente) -> Result<ProcesadorDelAgente, ErrorAgente> {
    let a = &config.agente;
    let ejecutor = ejecutor_de_ia(pool, a)?;
    let archivos = ServicioComandosArchivos::nuevo(
        EscrituraArchivosPg::nuevo(pool.clone()),
        EscrituraArchivosPg::nuevo(pool.clone()),
        AlmacenEnDisco::nuevo(a.dir_archivos.clone()),
        config.max_bytes,
    );
    let empresas = Arc::new(ServicioConsultasEmpresas::nuevo(LecturaEmpresasPg::nuevo(
        pool.clone(),
    )));
    // La biblioteca solo entrega a quien pidió la publicación los documentos de su rol (spec 025, Q8).
    let biblioteca = ServicioBiblioteca::nuevo(
        LecturaBibliotecaPg::nuevo(pool.clone()),
        EscrituraBibliotecaPg::nuevo(pool.clone()),
        RolesPorApi(Arc::new(crate::consultas_de_usuarios(pool, &empresas))),
    );
    let marcas = ServicioConsultasMarcas::nuevo(
        LecturaMarcasPg::nuevo(pool.clone()),
        LecturaEmpresasPg::nuevo(pool.clone()),
    );
    let arnes = Productor::nuevo(
        Puertos {
            escritura: EscrituraPublicacionesPg::nuevo(pool.clone()),
            reglas: ReglasRedPg::nuevo(pool.clone()),
            modelos: IaAdaptador::nuevo(ejecutor),
            archivos: ImagenesEnArchivos(archivos),
            render: RenderHttp::nuevo(cliente(a.render_tiempo)?, &a.render_url, REINTENTO_RENDER),
            prompts: PromptsEmbebidos::nuevo(),
            fuentes: FuentesDeBiblioteca::nuevo(biblioteca),
            marcas: MarcasDeEmpresas(marcas),
            entorno: EntornoDelSistema,
        },
        config.topes,
        config.laminas,
    );
    let usuarios = ServicioConsultasUsuarios::nuevo(
        LecturaUsuariosPg::nuevo(pool.clone()),
        EmpresasPorApi(Arc::clone(&empresas)),
    );
    Ok(Procesador::nuevo(
        cola_de_pedidos(pool, config.cola),
        ActoresDeUsuarios(usuarios),
        EmpresasActivas(ServicioConsultasEmpresas::nuevo(LecturaEmpresasPg::nuevo(
            pool.clone(),
        ))),
        aviso_a_coordinacion(pool),
        arnes,
        EntornoDelSistema,
        a.espera_sin_cupo,
    ))
}

/// El aviso a Coordinación cuando la IA se detiene (spec 022): lee empresas y personas por sus API públicas y encola el correo
/// con notificaciones, todo sobre el mismo `pool`. Lo usa [`armar`] como el puerto `AvisarCoordinacion` del procesador.
fn aviso_a_coordinacion(pool: &PgPool) -> AvisoParaCoordinacion {
    let empresas = || ServicioConsultasEmpresas::nuevo(LecturaEmpresasPg::nuevo(pool.clone()));
    AvisoACoordinacion::nuevo(
        empresas(),
        ServicioConsultasUsuarios::nuevo(
            LecturaUsuariosPg::nuevo(pool.clone()),
            EmpresasPorApi(Arc::new(empresas())),
        ),
        ServicioComandosNotificaciones::nuevo(EnviosPg::nuevo(pool.clone())),
        EntornoDelSistema,
    )
}

/// Toma un pedido de la cola y lo procesa ya, con el mismo armado que usa el trabajador. La usan las pruebas de integración y
/// los scripts; el servicio usa [`trabajador_de_publicaciones`]. Falla si el agente no se puede armar (por ejemplo, sin token).
pub async fn procesar_un_pedido_ahora(
    pool: &PgPool,
    config: &ConfigAgente,
) -> Result<ResultadoProcesar, ErrorAgente> {
    Ok(armar(pool, config)?.procesar_siguiente().await?)
}

/// Lanza el trabajador de publicaciones si el agente está encendido; si no, devuelve `None` y no arma nada. El trabajador es
/// una sola tarea ([`lanzar`]) que, en cada vuelta, toma hasta `CRM_AGENTE_TRABAJOS_POR_VUELTA` pedidos con
/// [`Procesador::procesar_siguiente`] y descansa `CRM_AGENTE_INTERVALO_MS`; se apaga con `apagado`. Quien lo lanza espera el
/// `JoinHandle` y deja en las trazas su error o pánico.
pub fn trabajador_de_publicaciones(
    pool: &PgPool,
    config: &ConfigAgente,
    apagado: watch::Receiver<bool>,
) -> Result<Option<JoinHandle<()>>, ErrorAgente> {
    if !config.encendido() {
        return Ok(None);
    }
    let procesador = Arc::new(armar(pool, config)?);
    let accion = move || {
        let procesador = Arc::clone(&procesador);
        async move { procesador.procesar_siguiente().await }
    };
    Ok(Some(lanzar(
        accion,
        ConfigTrabajador {
            nombre: "publicaciones",
            intervalo: config.agente.intervalo,
            por_vuelta: config.agente.trabajos_por_vuelta,
            espera_tras_error: ESPERA_TRAS_ERROR,
            espera_maxima: ESPERA_MAXIMA,
        },
        apagado,
    )))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod pruebas {
    use super::*;
    use plataforma::config::Config;

    /// El bloque del agente con los valores por defecto (apagado) más lo que se cambie.
    fn agente(cambios: &[(&str, &str)]) -> Agente {
        let mut vars: std::collections::HashMap<String, String> = [
            ("DATABASE_URL", "postgres://x"),
            ("KEYCLOAK_EMISOR", "http://kc/realms/crm"),
            ("KEYCLOAK_INTROSPECCION", "http://kc/i"),
            ("KEYCLOAK_CLIENTE", "crm-backend"),
            ("KEYCLOAK_SECRETO", "s"),
            ("CRM_SMTP_MODO", "local"),
            ("CRM_SMTP_HOST", "127.0.0.1"),
            ("CRM_SMTP_REMITENTE", "CRM <crm@renaser.pe>"),
        ]
        .iter()
        .map(|(k, v)| ((*k).into(), (*v).into()))
        .collect();
        vars.extend(cambios.iter().map(|(k, v)| ((*k).into(), (*v).into())));
        Config::leer(move |k| vars.get(k).cloned()).unwrap().agente
    }

    #[test]
    fn el_arriendo_cubre_el_trabajo_mas_el_paso_mas_largo_con_su_espera_de_turno() {
        // Por defecto el paso más largo es render: 3 intentos de 120 s y esperas de 2 s y 4 s = 366 s (más que el puente, 300 s).
        let a = agente(&[]);
        assert_eq!(paso_mas_largo(&a), Duration::from_secs(366));
        let c = config_agente(&a).unwrap();
        assert!(
            c.cola.arriendo() >= a.tiempo_trabajo + a.puente_tiempo * 2 + MARGEN_DEL_ARRIENDO,
            "{:?}",
            c.cola.arriendo()
        );
        assert_eq!(
            c.cola.arriendo(),
            a.tiempo_trabajo + Duration::from_secs(366 * 2) + MARGEN_DEL_ARRIENDO * 2
        );
        // Un puente más lento alarga el arriendo: el paso más largo manda.
        let lento = agente(&[("CRM_PUENTE_CHATGPT_TIEMPO_S", "900")]);
        assert_eq!(paso_mas_largo(&lento), Duration::from_secs(900));
        assert!(config_agente(&lento).unwrap().cola.arriendo() > c.cola.arriendo());
    }

    #[test]
    fn la_configuracion_por_defecto_sirve_y_el_arriendo_cubre_el_tiempo_del_trabajo() {
        let c = config_agente(&agente(&[])).unwrap();
        assert!(!c.encendido());
        let a = c.agente.tiempo_trabajo;
        assert!(
            c.cola.arriendo() >= a + MARGEN_DEL_ARRIENDO,
            "{:?}",
            c.cola.arriendo()
        );
        assert_eq!(c.topes.pasos, c.agente.max_pasos);
    }

    /// Un pool que no abre ninguna conexión hasta que se use, y apunta a un puerto donde no hay nadie.
    fn pool_sin_base() -> PgPool {
        sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://crm_app@127.0.0.1:1/ninguna")
            .unwrap()
    }

    #[tokio::test]
    async fn el_agente_apagado_no_arma_nada_ni_lanza_trabajador() {
        let c = config_agente(&agente(&[])).unwrap();
        let (_avisar, aviso) = watch::channel(false);
        assert!(
            trabajador_de_publicaciones(&pool_sin_base(), &c, aviso)
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn el_agente_encendido_sin_token_o_con_un_puente_que_no_sirve_no_arranca() {
        let (_avisar, aviso) = watch::channel(false);
        let mut a = agente(&[]);
        a.encendido = true;
        let sin_token = config_agente(&a).unwrap();
        let e = trabajador_de_publicaciones(&pool_sin_base(), &sin_token, aviso.clone()).unwrap_err();
        assert!(matches!(e, ErrorAgente::SinToken), "{e:?}");
        a.puente_token = Some("t".into());
        a.puente_url = "https://puente.publico".into();
        let https = config_agente(&a).unwrap();
        let e = trabajador_de_publicaciones(&pool_sin_base(), &https, aviso).unwrap_err();
        assert!(
            matches!(e, ErrorAgente::Armado(ErrorArmado::DireccionInvalida)),
            "{e:?}"
        );
    }

    #[tokio::test]
    async fn el_agente_encendido_lanza_el_trabajador_y_se_apaga_con_el_aviso() {
        let mut a = agente(&[]);
        a.encendido = true;
        a.puente_token = Some("token-de-prueba".into());
        let c = config_agente(&a).unwrap();
        let (avisar, aviso) = watch::channel(false);
        let tarea = trabajador_de_publicaciones(&pool_sin_base(), &c, aviso)
            .unwrap()
            .expect("encendido: debe lanzar el trabajador");
        tokio::time::sleep(Duration::from_millis(100)).await;
        avisar.send(true).unwrap();
        tokio::time::timeout(Duration::from_secs(5), tarea)
            .await
            .expect("no se apagó")
            .unwrap();
    }

    #[test]
    fn la_configuracion_para_encolar_es_valida() {
        assert!(config_para_encolar().is_ok());
    }

    #[test]
    fn un_rango_de_laminas_al_reves_no_pasa_la_validacion_del_agente() {
        let mut a = agente(&[]);
        a.laminas_min = 6;
        a.laminas_max = 5;
        assert!(matches!(config_agente(&a), Err(ErrorAgente::Laminas(_))));
    }

    #[test]
    fn pasos_o_bytes_en_cero_no_pasan_la_validacion_del_agente() {
        let mut a = agente(&[]);
        a.max_pasos = 0;
        assert!(matches!(config_agente(&a), Err(ErrorAgente::PasosCero)));
        let mut a = agente(&[]);
        a.max_bytes_archivo = 0;
        assert!(matches!(config_agente(&a), Err(ErrorAgente::BytesCero)));
        let mut a = agente(&[]);
        a.tiempo_trabajo = Duration::ZERO;
        assert!(matches!(config_agente(&a), Err(ErrorAgente::Topes(_))));
    }
}
