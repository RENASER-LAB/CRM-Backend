//! Base de datos: el pool con sus topes, las migraciones de cada módulo, la transacción por empresa (seguridad por
//! fila) y la traducción de errores de SQLx a [`ErrorAlmacen`].

use kernel::{EmpresaId, ErrorAlmacen};
use sqlx::migrate::Migrator;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{PgPool, Postgres, Transaction};
use std::str::FromStr;
use std::time::Duration;

/// Tope de una consulta: si tarda más, PostgreSQL la corta y libera la conexión.
const TIEMPO_CONSULTA: &str = "5s";
/// Cuánto espera un pedido por una conexión libre antes de rendirse con «no disponible».
const ESPERA_CONEXION: Duration = Duration::from_secs(3);
/// Intentos al arrancar, por si la base todavía se está levantando.
const INTENTOS_AL_ARRANCAR: u32 = 10;

/// Crea el pool con tope de conexiones, espera máxima y `statement_timeout`. Reintenta al arrancar con espera
/// creciente: si la base tarda en levantar, el servicio no se cae.
pub async fn conectar(url: &str, max_conexiones: u32) -> Result<PgPool, sqlx::Error> {
    let opciones = PgConnectOptions::from_str(url)?
        .application_name("crm-backend")
        .options([("statement_timeout", TIEMPO_CONSULTA)]);
    let mut espera = Duration::from_millis(250);
    for intento in 1..=INTENTOS_AL_ARRANCAR {
        let pool = PgPoolOptions::new()
            .max_connections(max_conexiones)
            .acquire_timeout(ESPERA_CONEXION)
            .connect_with(opciones.clone())
            .await;
        match pool {
            Ok(pool) => return Ok(pool),
            Err(e) if intento < INTENTOS_AL_ARRANCAR => {
                tracing::warn!(intento, error = %e, "la base no responde todavía; se reintenta");
                tokio::time::sleep(espera).await;
                espera = (espera * 2).min(Duration::from_secs(5));
            }
            Err(e) => return Err(e),
        }
    }
    Err(sqlx::Error::PoolTimedOut)
}

/// Corre las migraciones de un módulo en su propio esquema, con su propio registro `<esquema>._sqlx_migrations`
/// (ARCH-04). Se usa una vez por módulo al arrancar, en el orden en que dependen.
pub async fn migrar(
    pool: &PgPool,
    mut migraciones: Migrator,
    esquema: &'static str,
) -> Result<(), sqlx::Error> {
    migraciones.create_schema(esquema);
    migraciones.dangerous_set_table_name(format!("{esquema}._sqlx_migrations"));
    migraciones.run(pool).await?;
    Ok(())
}

/// Abre una transacción que solo ve la empresa dada: fija `app.empresa_id`, que leen las políticas de seguridad por
/// fila. Al terminar la transacción, el valor se borra solo.
pub async fn transaccion_de(
    pool: &PgPool,
    empresa: EmpresaId,
) -> Result<Transaction<'static, Postgres>, ErrorAlmacen> {
    let mut tx = pool.begin().await.map_err(error_almacen)?;
    sqlx::query("SELECT set_config('app.empresa_id', $1, true)")
        .bind(empresa.valor().to_string())
        .execute(&mut *tx)
        .await
        .map_err(error_almacen)?;
    Ok(tx)
}

/// Traduce un error de SQLx: sin conexión o sin tiempo es «no disponible» (se puede reintentar); lo demás es interno.
pub fn error_almacen(e: sqlx::Error) -> ErrorAlmacen {
    match e {
        sqlx::Error::PoolTimedOut | sqlx::Error::PoolClosed | sqlx::Error::Io(_) => {
            ErrorAlmacen::NoDisponible
        }
        sqlx::Error::Database(ref d) if d.code().as_deref() == Some(CONSULTA_CANCELADA) => {
            ErrorAlmacen::NoDisponible
        }
        otro => ErrorAlmacen::Interno(otro.to_string()),
    }
}

/// Código de PostgreSQL de una consulta cortada por `statement_timeout`.
const CONSULTA_CANCELADA: &str = "57014";

/// ¿El error es una violación de la restricción única `restriccion`? Sirve para responder «ya existe».
pub fn viola_unica(e: &sqlx::Error, restriccion: &str) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.is_unique_violation() && d.constraint() == Some(restriccion))
}

/// ¿El error es una violación de la clave foránea `restriccion`? Sirve para responder «no existe».
pub fn viola_foranea(e: &sqlx::Error, restriccion: &str) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.is_foreign_key_violation() && d.constraint() == Some(restriccion))
}
