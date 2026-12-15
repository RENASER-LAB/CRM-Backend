//! Raíz de composición (`apps/api`): crea los adaptadores, los inyecta en los casos de uso y monta las rutas. Es el
//! único lugar que conoce a todos los módulos (sección 3 de `arquitectura.md`).

pub mod auditoria;
mod roles_base;

use auditoria::{ServicioAuditoria, Unidas};
use axum::Router;
use axum::middleware::from_fn_with_state;
use empresas_application::{ServicioComandosEmpresas, ServicioConsultasEmpresas};
use empresas_outbound::{EscrituraEmpresasPg, LecturaEmpresasPg};
use identidad_application::ServicioIdentidad;
use identidad_inbound::exigir_sesion;
use identidad_outbound::{
    ConfigKeycloak, ErrorConfig, IntrospeccionKeycloak, PersonasPorApi, RepoIdentidadesPg,
};
use plataforma::config::Keycloak;
use plataforma::{bd, http};
use roles_base::ComandosEmpresasConRolesBase;
pub use roles_base::{completar_roles_ahora, completar_roles_cada};
use sqlx::PgPool;
use std::sync::Arc;
use std::time::Duration;
use usuarios_application::{ServicioComandosUsuarios, ServicioConsultasUsuarios};
use usuarios_outbound::{EmpresasPorApi, EscrituraUsuariosPg, LecturaUsuariosPg};

type ConsultasDeEmpresas = ServicioConsultasEmpresas<LecturaEmpresasPg>;
type ConsultasDeUsuarios = ServicioConsultasUsuarios<LecturaUsuariosPg, EmpresasPorApi<ConsultasDeEmpresas>>;
type Identidad =
    ServicioIdentidad<IntrospeccionKeycloak, RepoIdentidadesPg, PersonasPorApi<ConsultasDeUsuarios>>;

/// Corre las migraciones de cada módulo en orden de dependencia: usuarios apunta a `empresas.empresas` e identidad a
/// `usuarios.usuarios`. Solo migra: los roles base de las empresas que no los tengan los completa [`completar_roles_cada`]
/// por las API de los módulos, sin que ninguno lea las tablas del otro.
pub async fn migrar(pool: &PgPool) -> Result<(), sqlx::Error> {
    bd::migrar(pool, empresas_outbound::migraciones(), empresas_outbound::ESQUEMA).await?;
    bd::migrar(pool, usuarios_outbound::migraciones(), usuarios_outbound::ESQUEMA).await?;
    bd::migrar(
        pool,
        identidad_outbound::migraciones(),
        identidad_outbound::ESQUEMA,
    )
    .await
}

/// Arma la aplicación. En cada módulo hay un servicio de comandos y otro de consultas, con su adaptador de PostgreSQL
/// cada uno sobre el mismo pool. Usuarios consulta a empresas por su API (`ConsultaEmpresas`) e identidad consulta a
/// usuarios por la suya (`ConsultaPersonas`). Crear una empresa pide además sus roles base a usuarios por
/// `AsegurarRolesBase` ([`ComandosEmpresasConRolesBase`]). La auditoría de una empresa junta la de los dos módulos por su
/// API ([`auditoria::Unidas`]). Las rutas de empresas y usuarios exigen sesión con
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
    let comandos_empresas = Arc::new(ComandosEmpresasConRolesBase::nuevo(
        Arc::new(ServicioComandosEmpresas::nuevo(EscrituraEmpresasPg::nuevo(
            pool.clone(),
        ))),
        Arc::clone(&comandos_usuarios),
    ));
    let consultas_auditoria = Arc::new(ServicioAuditoria::nuevo(
        Arc::clone(&consultas_empresas),
        Unidas(
            LecturaEmpresasPg::nuevo(pool.clone()),
            LecturaUsuariosPg::nuevo(pool.clone()),
        ),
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
        .merge(usuarios_inbound::rutas(comandos_usuarios, consultas_usuarios))
        .merge(auditoria::rutas(consultas_auditoria))
        .route_layer(from_fn_with_state(identidad, exigir_sesion::<Identidad>));
    let rutas = protegidas.merge(http::rutas_salud(pool));
    Ok(http::con_capas(rutas, tiempo_pedido))
}
