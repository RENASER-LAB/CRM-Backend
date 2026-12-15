//! Raíz de composición (`apps/api`): crea los adaptadores, los inyecta en los casos de uso y monta las rutas. Es el
//! único lugar que conoce a todos los módulos (sección 3 de `arquitectura.md`).

mod avisos;
mod roles_base;

use avisos::ComandosUsuariosConAviso;
use axum::Router;
use axum::middleware::from_fn_with_state;
use empresas_application::{ServicioComandosEmpresas, ServicioConsultasEmpresas};
use empresas_outbound::{EscrituraEmpresasPg, LecturaEmpresasPg};
use identidad_application::ServicioIdentidad;
use identidad_inbound::exigir_sesion;
use identidad_outbound::{
    ConfigKeycloak, ErrorConfig, IntrospeccionKeycloak, PersonasPorApi, RepoIdentidadesPg,
};
use notificaciones_application::{ConfigCola, ServicioCola, ServicioComandosNotificaciones};
use notificaciones_domain::PoliticaReintentos;
use notificaciones_inbound::ConfigTrabajador;
use notificaciones_outbound::{ConfigSmtp, CorreoSmtp, DatosSmtp, EnviosPg, ErrorConfigSmtp};
use plataforma::config::{Keycloak, Smtp};
use plataforma::{bd, http};
use roles_base::ComandosEmpresasConRolesBase;
pub use roles_base::{completar_roles_ahora, completar_roles_cada};
use sqlx::PgPool;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use usuarios_application::{ServicioComandosUsuarios, ServicioConsultasUsuarios};
use usuarios_outbound::{EmpresasPorApi, EscrituraUsuariosPg, LecturaUsuariosPg};

type ConsultasDeEmpresas = ServicioConsultasEmpresas<LecturaEmpresasPg>;
type ConsultasDeUsuarios = ServicioConsultasUsuarios<LecturaUsuariosPg, EmpresasPorApi<ConsultasDeEmpresas>>;
type Identidad =
    ServicioIdentidad<IntrospeccionKeycloak, RepoIdentidadesPg, PersonasPorApi<ConsultasDeUsuarios>>;

/// Corre las migraciones de cada módulo en orden de dependencia: usuarios y notificaciones apuntan a `empresas.empresas`
/// e identidad a `usuarios.usuarios`. Solo migra: los roles base de las empresas que no los tengan los completa
/// [`completar_roles_cada`] por las API de los módulos, sin que ninguno lea las tablas del otro.
pub async fn migrar(pool: &PgPool) -> Result<(), sqlx::Error> {
    bd::migrar(pool, empresas_outbound::migraciones(), empresas_outbound::ESQUEMA).await?;
    bd::migrar(pool, usuarios_outbound::migraciones(), usuarios_outbound::ESQUEMA).await?;
    bd::migrar(
        pool,
        identidad_outbound::migraciones(),
        identidad_outbound::ESQUEMA,
    )
    .await?;
    bd::migrar(
        pool,
        notificaciones_outbound::migraciones(),
        notificaciones_outbound::ESQUEMA,
    )
    .await
}

/// Cuántos correos toma el trabajador por vuelta.
const LOTE_DE_CORREOS: u16 = 10;
/// Cuánto se reserva un correo tomado. Tiene que ser mayor que el tiempo máximo de un envío (30 s en `ConfigSmtp`).
const ARRIENDO_DE_CORREOS: Duration = Duration::from_secs(120);
/// Intentos por correo y espera entre ellos: 30 s, 1 min, 2 min… hasta 1 h; al octavo intento pasa a `fallido`.
const INTENTOS_DE_CORREO: u32 = 8;
const ESPERA_BASE_DE_CORREO: Duration = Duration::from_secs(30);
const ESPERA_MAXIMA_DE_CORREO: Duration = Duration::from_secs(3600);

/// Arma la aplicación. En cada módulo hay un servicio de comandos y otro de consultas, con su adaptador de PostgreSQL
/// cada uno sobre el mismo pool. Usuarios consulta a empresas por su API (`ConsultaEmpresas`) e identidad consulta a
/// usuarios por la suya (`ConsultaPersonas`). Crear una empresa pide además sus roles base a usuarios por
/// `AsegurarRolesBase` ([`ComandosEmpresasConRolesBase`]) y agregar a una persona encola su aviso por correo con
/// `EncolarAviso` ([`ComandosUsuariosConAviso`]); el trabajador que manda esos correos es [`trabajador_de_correo`]. Las rutas de empresas y usuarios exigen sesión con
/// [`exigir_sesion`]; `salud` y `listo`, no. Todo va envuelto en las capas de resiliencia de [`http::con_capas`]. Falla
/// si la configuración de Keycloak no sirve.
pub fn aplicacion(pool: PgPool, tiempo_pedido: Duration, keycloak: Keycloak) -> Result<Router, ErrorConfig> {
    let consultas_empresas = Arc::new(ServicioConsultasEmpresas::nuevo(LecturaEmpresasPg::nuevo(
        pool.clone(),
    )));
    let comandos_usuarios = Arc::new(ServicioComandosUsuarios::nuevo(
        EscrituraUsuariosPg::nuevo(pool.clone()),
        EmpresasPorApi(Arc::clone(&consultas_empresas)),
    ));
    let consultas_usuarios = Arc::new(ServicioConsultasUsuarios::nuevo(
        LecturaUsuariosPg::nuevo(pool.clone()),
        EmpresasPorApi(Arc::clone(&consultas_empresas)),
    ));
    let comandos_usuarios_con_aviso = Arc::new(ComandosUsuariosConAviso::nuevo(
        Arc::clone(&comandos_usuarios),
        Arc::clone(&consultas_empresas),
        Arc::new(ServicioComandosNotificaciones::nuevo(EnviosPg::nuevo(
            pool.clone(),
        ))),
    ));
    let comandos_empresas = Arc::new(ComandosEmpresasConRolesBase::nuevo(
        Arc::new(ServicioComandosEmpresas::nuevo(EscrituraEmpresasPg::nuevo(
            pool.clone(),
        ))),
        Arc::clone(&comandos_usuarios),
    ));
    let identidad: Arc<Identidad> = Arc::new(ServicioIdentidad::nuevo(
        IntrospeccionKeycloak::nuevo(ConfigKeycloak {
            emisor: keycloak.emisor,
            url_introspeccion: keycloak.url_introspeccion,
            cliente: keycloak.cliente,
            secreto: keycloak.secreto,
        })?,
        RepoIdentidadesPg::nuevo(pool.clone()),
        PersonasPorApi(Arc::clone(&consultas_usuarios)),
    ));
    let protegidas = Router::new()
        .merge(empresas_inbound::rutas(comandos_empresas, consultas_empresas))
        .merge(usuarios_inbound::rutas(
            comandos_usuarios_con_aviso,
            consultas_usuarios,
        ))
        .route_layer(from_fn_with_state(identidad, exigir_sesion::<Identidad>));
    let rutas = protegidas.merge(http::rutas_salud(pool));
    Ok(http::con_capas(rutas, tiempo_pedido))
}

/// Valida la configuración del correo con las reglas de [`ConfigSmtp::validar`] (modo, host de loopback en el modo local,
/// credenciales). `main` la llama antes de migrar: si no sirve, el servicio no arranca y no se manda nada.
pub fn config_smtp(smtp: &Smtp) -> Result<ConfigSmtp, ErrorConfigSmtp> {
    ConfigSmtp::validar(DatosSmtp {
        modo: &smtp.modo,
        host: &smtp.host,
        puerto: smtp.puerto,
        usuario: smtp.usuario.as_deref(),
        clave: smtp.clave.as_deref(),
        remitente: &smtp.remitente,
    })
}

/// Lanza el trabajador que manda los correos de la cola: [`ServicioCola`] sobre [`EnviosPg`] (la cola en PostgreSQL) y
/// [`CorreoSmtp`] (`lettre`), movido por el trabajador supervisado de `notificaciones-inbound`. Corre hasta que `apagado`
/// valga `true`; el `JoinHandle` se espera al apagar para no cortar un envío a la mitad. Falla si no se puede preparar la
/// conexión TLS.
pub fn trabajador_de_correo(
    pool: PgPool,
    smtp: &ConfigSmtp,
    apagado: watch::Receiver<bool>,
) -> Result<JoinHandle<()>, ErrorConfigSmtp> {
    let servicio = ServicioCola::nuevo(
        EnviosPg::nuevo(pool),
        CorreoSmtp::nuevo(smtp)?,
        ConfigCola {
            lote: LOTE_DE_CORREOS,
            arriendo: ARRIENDO_DE_CORREOS,
            politica: PoliticaReintentos::nueva(
                INTENTOS_DE_CORREO,
                ESPERA_BASE_DE_CORREO,
                ESPERA_MAXIMA_DE_CORREO,
            ),
        },
    );
    Ok(notificaciones_inbound::lanzar(
        Arc::new(servicio),
        ConfigTrabajador::default(),
        apagado,
    ))
}
