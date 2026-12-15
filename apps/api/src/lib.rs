//! Raíz de composición (`apps/api`): crea los adaptadores, los inyecta en los casos de uso y monta las rutas. Es el
//! único lugar que conoce a todos los módulos (sección 3 de `arquitectura.md`).

use axum::Router;
use empresas_application::ServicioEmpresas;
use empresas_outbound::RepoEmpresasPg;
use plataforma::{bd, http};
use sqlx::PgPool;
use std::sync::Arc;
use std::time::Duration;
use usuarios_application::ServicioUsuarios;
use usuarios_outbound::{EmpresasPorApi, RepoUsuariosPg};

/// Corre las migraciones de cada módulo en orden de dependencia: usuarios apunta a `empresas.empresas`.
pub async fn migrar(pool: &PgPool) -> Result<(), sqlx::Error> {
    bd::migrar(pool, empresas_outbound::migraciones(), empresas_outbound::ESQUEMA).await?;
    bd::migrar(pool, usuarios_outbound::migraciones(), usuarios_outbound::ESQUEMA).await
}

/// Arma la aplicación: servicios con sus repositorios, usuarios con la consulta a empresas por su API, rutas de los
/// dos módulos más `salud` y `listo`, todo envuelto en las capas de resiliencia de [`http::con_capas`].
pub fn aplicacion(pool: PgPool, tiempo_pedido: Duration) -> Router {
    let empresas = Arc::new(ServicioEmpresas::nuevo(RepoEmpresasPg::nuevo(pool.clone())));
    let usuarios = Arc::new(ServicioUsuarios::nuevo(
        RepoUsuariosPg::nuevo(pool.clone()),
        EmpresasPorApi(Arc::clone(&empresas)),
    ));
    let rutas = Router::new()
        .merge(empresas_inbound::rutas(empresas))
        .merge(usuarios_inbound::rutas(usuarios))
        .merge(http::rutas_salud(pool));
    http::con_capas(rutas, tiempo_pedido)
}
