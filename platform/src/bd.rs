//! Base de datos: el pool con sus topes, las migraciones de cada módulo, la transacción por empresa (seguridad por
//! fila) y la traducción de errores de SQLx a [`ErrorAlmacen`].

use kernel::{EmpresaId, ErrorAlmacen};
use sqlx::migrate::Migrator;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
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

/// Abre una transacción sin fijar empresa: para lo que escribe primero y recién entonces sabe de qué empresa es (crear
/// una empresa). Después hay que llamar a [`fijar_empresa`] antes de tocar una tabla con seguridad por fila.
pub async fn transaccion(pool: &PgPool) -> Result<Transaction<'static, Postgres>, ErrorAlmacen> {
    pool.begin().await.map_err(error_almacen)
}

/// Fija `app.empresa_id` en la transacción en curso, que es lo que leen las políticas de seguridad por fila. Al terminar
/// la transacción, el valor se borra solo. La usan [`transaccion_de`] y quien abrió la transacción con [`transaccion`].
pub async fn fijar_empresa(conexion: &mut PgConnection, empresa: EmpresaId) -> Result<(), ErrorAlmacen> {
    sqlx::query("SELECT set_config('app.empresa_id', $1, true)")
        .bind(empresa.valor().to_string())
        .execute(conexion)
        .await
        .map_err(error_almacen)?;
    Ok(())
}

/// Abre una transacción que solo ve la empresa dada, con [`transaccion`] y [`fijar_empresa`]. Al terminar la
/// transacción, el valor se borra solo.
pub async fn transaccion_de(
    pool: &PgPool,
    empresa: EmpresaId,
) -> Result<Transaction<'static, Postgres>, ErrorAlmacen> {
    let mut tx = transaccion(pool).await?;
    fijar_empresa(&mut tx, empresa).await?;
    Ok(tx)
}

/// Traduce un error de SQLx: sin conexión o sin tiempo es «no disponible» (se puede reintentar); lo demás es interno.
pub fn error_almacen(e: sqlx::Error) -> ErrorAlmacen {
    match e {
        sqlx::Error::PoolTimedOut | sqlx::Error::PoolClosed | sqlx::Error::Io(_) => {
            ErrorAlmacen::NoDisponible
        }
        sqlx::Error::Database(ref d) if d.code().is_some_and(|c| es_pasajero(&c)) => {
            ErrorAlmacen::NoDisponible
        }
        otro => ErrorAlmacen::Interno(otro.to_string()),
    }
}

/// ¿El código de PostgreSQL es de una falla pasajera, que se arregla reintentando? Consulta cortada por tiempo
/// (57014), base apagándose (57P01), sin conexiones libres (53300), conexión caída (clase 08), conflicto de
/// serialización (40001) y bloqueo mutuo (40P01). Se responden como «no disponible» (503), no como 500.
fn es_pasajero(codigo: &str) -> bool {
    matches!(codigo, "57014" | "57P01" | "53300" | "40001" | "40P01") || codigo.starts_with("08")
}

/// ¿El error es una violación de la restricción única `restriccion`? Sirve para responder «ya existe».
pub fn viola_unica(e: &sqlx::Error, restriccion: &str) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.is_unique_violation() && d.constraint() == Some(restriccion))
}

/// ¿El error es una violación de la clave foránea `restriccion`? Sirve para responder «no existe».
pub fn viola_foranea(e: &sqlx::Error, restriccion: &str) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.is_foreign_key_violation() && d.constraint() == Some(restriccion))
}

#[cfg(test)]
mod pruebas {
    use super::es_pasajero;

    #[test]
    fn las_fallas_pasajeras_de_postgresql_se_reconocen() {
        for c in ["57014", "57P01", "53300", "40001", "40P01", "08006", "08001"] {
            assert!(es_pasajero(c), "{c}");
        }
        for c in ["23505", "23503", "42601"] {
            assert!(!es_pasajero(c), "{c}");
        }
    }
}
