//! Raíz de composición (`apps/api`): crea los adaptadores, los inyecta en los casos de uso y monta las rutas. Es el
//! único lugar que conoce a todos los módulos (sección 3 de `arquitectura.md`).

use axum::Router;
use axum::http::header;
use axum::middleware::from_fn_with_state;
use axum::routing::get;
use empresas_application::ServicioEmpresas;
use empresas_outbound::RepoEmpresasPg;
use identidad_application::ServicioIdentidad;
use identidad_inbound::exigir_sesion;
use identidad_outbound::{
    ConfigKeycloak, ErrorConfig, IntrospeccionKeycloak, PersonasPorApi, RepoIdentidadesPg,
};
use plataforma::config::Keycloak;
use plataforma::{bd, http};
use sqlx::PgPool;
use std::sync::Arc;
use std::time::Duration;
use usuarios_application::ServicioUsuarios;
use usuarios_outbound::{EmpresasPorApi, RepoUsuariosPg};

type Empresas = ServicioEmpresas<RepoEmpresasPg>;
type Usuarios = ServicioUsuarios<RepoUsuariosPg, EmpresasPorApi<Empresas>>;
type Identidad = ServicioIdentidad<IntrospeccionKeycloak, RepoIdentidadesPg, PersonasPorApi<Usuarios>>;

/// El contrato OpenAPI de la API, escrito a mano en `docs/api/openapi.json` y embebido al compilar: lo que sirve
/// `GET /openapi.json` es siempre el archivo del repositorio.
const CONTRATO: &str = include_str!("../../../docs/api/openapi.json");

/// `GET /openapi.json`: responde [`CONTRATO`] como JSON, sin token (no es secreto). Lo monta [`aplicacion`] fuera de
/// `/v1` y de la sesión; Swagger UI y ZAP lo leen de aquí o del archivo.
fn rutas_contrato() -> Router {
    Router::new().route(
        "/openapi.json",
        get(|| async { ([(header::CONTENT_TYPE, "application/json")], CONTRATO) }),
    )
}

/// Corre las migraciones de cada módulo en orden de dependencia: usuarios apunta a `empresas.empresas` e identidad a
/// `usuarios.usuarios`.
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

/// Arma la aplicación: servicios con sus repositorios; usuarios consulta empresas por su API e identidad consulta
/// usuarios por la suya. Las rutas de empresas y usuarios exigen sesión con [`exigir_sesion`]; `salud`, `listo` y
/// `openapi.json` ([`rutas_contrato`]), no.
/// Todo va envuelto en las capas de resiliencia de [`http::con_capas`]. Falla si la configuración de Keycloak no sirve.
pub fn aplicacion(pool: PgPool, tiempo_pedido: Duration, keycloak: Keycloak) -> Result<Router, ErrorConfig> {
    let empresas = Arc::new(ServicioEmpresas::nuevo(RepoEmpresasPg::nuevo(pool.clone())));
    let usuarios = Arc::new(ServicioUsuarios::nuevo(
        RepoUsuariosPg::nuevo(pool.clone()),
        EmpresasPorApi(Arc::clone(&empresas)),
    ));
    let identidad: Arc<Identidad> = Arc::new(ServicioIdentidad::nuevo(
        IntrospeccionKeycloak::nuevo(ConfigKeycloak {
            emisor: keycloak.emisor,
            url_introspeccion: keycloak.url_introspeccion,
            cliente: keycloak.cliente,
            secreto: keycloak.secreto,
        })?,
        RepoIdentidadesPg::nuevo(pool.clone()),
        PersonasPorApi(Arc::clone(&usuarios)),
    ));
    let protegidas = Router::new()
        .merge(empresas_inbound::rutas(empresas))
        .merge(usuarios_inbound::rutas(usuarios))
        .route_layer(from_fn_with_state(identidad, exigir_sesion::<Identidad>));
    let rutas = protegidas.merge(http::rutas_salud(pool)).merge(rutas_contrato());
    Ok(http::con_capas(rutas, tiempo_pedido))
}
