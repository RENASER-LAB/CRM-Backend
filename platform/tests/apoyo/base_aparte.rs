//! Apoyo compartido de las pruebas de migraciones sobre una base con datos (issues #46 y #51): crear y borrar una base aparte,
//! migrar un módulo solo hasta cierta migración, contar las aplicadas y revisar que las tablas sigan con la seguridad por fila
//! FORZADA. No es una prueba ni un crate: cada archivo de pruebas lo incluye con `#[path = "…/platform/tests/apoyo/base_aparte.rs"]`
//! (lo usan `ia`, `seguimiento`, `ventas` y `notificaciones`), así no se copia. Necesita `plataforma`, `sqlx` y `uuid` en el crate que lo
//! incluye.
#![allow(dead_code, clippy::unwrap_used)]

use plataforma::bd;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use std::str::FromStr;
use uuid::Uuid;

/// Migra un módulo solo hasta la migración `hasta` (la última de antes del cambio que se prueba), con su propio registro
/// `<esquema>._sqlx_migrations` como [`bd::migrar`].
pub async fn migrar_hasta(
    pool: &PgPool,
    mut migraciones: sqlx::migrate::Migrator,
    esquema: &'static str,
    hasta: i64,
) {
    migraciones.create_schema(esquema);
    migraciones.dangerous_set_table_name(format!("{esquema}._sqlx_migrations"));
    migraciones.run_to(hasta, pool).await.unwrap();
}

/// ¿Todas las `tablas` (con su esquema) siguen con la seguridad por fila FORZADA? Las migraciones de claves se la quitan un
/// momento para poder comprobar las filas viejas: nunca puede quedar sin ella.
pub async fn todas_forzadas(pool: &PgPool, tablas: &[&str]) -> bool {
    let tablas: Vec<String> = tablas.iter().map(|t| (*t).to_owned()).collect();
    sqlx::query_scalar(
        "SELECT bool_and(relforcerowsecurity) FROM pg_class WHERE oid = ANY (SELECT unnest($1::text[])::regclass)",
    )
    .bind(&tablas)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Cuántas migraciones de `esquema` quedaron aplicadas con éxito.
pub async fn aplicadas(pool: &PgPool, esquema: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM {esquema}._sqlx_migrations WHERE success"
    )))
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Crea una base aparte (`<prefijo>_<doce letras o dígitos>`), corre `prueba` con su pool de dueño y la borra, también si la prueba
/// falla. El dueño de las tablas puede crear bases (`scripts/bd-prueba.sh`) sin ser superusuario. Sin `TEST_DATABASE_URL_MIGRACIONES`
/// no hace nada, salvo con `EXIGIR_BD=1`, que falla.
pub async fn en_base_aparte<F, Fut>(prefijo: &str, prueba: F)
where
    F: FnOnce(PgPool) -> Fut,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let Ok(url) = std::env::var("TEST_DATABASE_URL_MIGRACIONES") else {
        assert!(
            std::env::var("EXIGIR_BD").is_err(),
            "EXIGIR_BD=1 exige la base de prueba"
        );
        return;
    };
    // El nombre lo genera la prueba (letras y dígitos), no viene de fuera.
    let nombre = format!("{prefijo}_{}", &Uuid::new_v4().simple().to_string()[..12]);
    let general = bd::conectar_para_migrar(&url).await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {nombre}")))
        .execute(&general)
        .await
        .unwrap();
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect_with(PgConnectOptions::from_str(&url).unwrap().database(&nombre))
        .await
        .unwrap();
    let resultado = tokio::spawn(prueba(pool.clone())).await;
    pool.close().await;
    // Sin FORCE: crm_migraciones no puede cortar un autovacuum (42501, issue #69). Un DROP normal lo detiene solo y espera a
    // que salga. https://www.postgresql.org/docs/18/sql-dropdatabase.html
    let borrada = sqlx::query(sqlx::AssertSqlSafe(format!("DROP DATABASE {nombre}")))
        .execute(&general)
        .await;
    general.close().await;
    // Primero lo que dijo la prueba: si falló, ese es el error que importa.
    resultado.unwrap();
    borrada.unwrap();
}
