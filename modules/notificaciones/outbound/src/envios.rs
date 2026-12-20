//! La cola de salida en PostgreSQL. Cada operación es una transacción corta (ARCH-06): encolar usa la transacción de su
//! empresa ([`transaccion_de`]); tomar, registrar y soltar usan la del trabajador, que fija `app.trabajador` para que
//! valga su política de seguridad por fila. Implementa [`GuardarEnvio`] y [`ColaDeEnvios`].

use crate::filas::FilaEnvio;
use kernel::{EmpresaId, ErrorAlmacen};
use notificaciones_api::Encolado;
use notificaciones_application::ports::outbound::{ColaDeEnvios, GuardarEnvio};
use notificaciones_domain::{Decision, Envio, MOTIVO_SIN_INTENTOS, NuevoEnvio, PoliticaReintentos};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::{PgPool, Postgres, Transaction};
use std::time::Duration;
use uuid::Uuid;

/// Fija `app.trabajador`, que es lo que lee la política `del_trabajador_*`.
const SQL_TRABAJADOR: &str = "SELECT set_config('app.trabajador', 'notificaciones', true)";

/// Pasa a fallido el envío pendiente cuyo momento llegó y que ya no tiene intentos: se tomó tantas veces sin confirmarse
/// (el servicio se cayó en cada intento) que no se manda otra vez.
const SQL_FALLAR_AGOTADOS: &str = "UPDATE notificaciones.envios
    SET estado = 'fallido', ultimo_error = $2, actualizado_en = now()
    WHERE estado = 'pendiente' AND intentos >= $1 AND proximo_intento <= now()";

/// Toma el lote: el `SELECT … FOR UPDATE SKIP LOCKED` escoge las filas que ningún otro trabajador tiene bloqueadas y el
/// `UPDATE` las arrienda (sube los intentos y corre el próximo intento) en la misma sentencia.
const SQL_TOMAR: &str = "WITH tomados AS (
        SELECT id FROM notificaciones.envios
        WHERE estado = 'pendiente' AND proximo_intento <= now()
        ORDER BY proximo_intento, id
        LIMIT $1
        FOR UPDATE SKIP LOCKED)
    UPDATE notificaciones.envios e
    SET intentos = e.intentos + 1, proximo_intento = now() + make_interval(secs => $2), actualizado_en = now()
    FROM tomados t WHERE e.id = t.id
    RETURNING e.id, e.empresa_id, e.clave, e.destinatario_correo, e.destinatario_nombre, e.asunto, e.cuerpo, e.intentos";

/// El motivo de un envío cuyos datos guardados ya no pasan la validación del dominio: no se puede mandar.
pub const MOTIVO_DATO_ROTO: &str = "los datos guardados del envío no son válidos";

/// Los tres resultados de un intento. Todos exigen que la fila siga pendiente y con los intentos con que se tomó.
/// Al quedar enviado, el disparador de la migración 0002 borra el texto: crm_app sigue sin permiso para cambiarlo.
const SQL_ENVIADO: &str = "UPDATE notificaciones.envios
    SET estado = 'enviado', enviado_en = now(), ultimo_error = NULL, actualizado_en = now()
    WHERE id = $1 AND estado = 'pendiente' AND intentos = $2";
const SQL_REINTENTAR: &str = "UPDATE notificaciones.envios
    SET proximo_intento = now() + make_interval(secs => $3), ultimo_error = $4, actualizado_en = now()
    WHERE id = $1 AND estado = 'pendiente' AND intentos = $2";
const SQL_FALLIDO: &str = "UPDATE notificaciones.envios
    SET estado = 'fallido', ultimo_error = $3, actualizado_en = now()
    WHERE id = $1 AND estado = 'pendiente' AND intentos = $2";
/// Devuelve un envío tomado que no se mandó: le quita el intento y lo deja disponible ya.
const SQL_SOLTAR: &str = "UPDATE notificaciones.envios
    SET intentos = intentos - 1, proximo_intento = now(), actualizado_en = now()
    WHERE id = $1 AND estado = 'pendiente' AND intentos = $2 AND intentos >= 1";

/// La cola de salida en PostgreSQL.
#[derive(Clone)]
pub struct EnviosPg {
    pool: PgPool,
}

impl EnviosPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Abre una transacción del trabajador: ve y actualiza los envíos de todas las empresas, y nada más.
    async fn transaccion_del_trabajador(&self) -> Result<Transaction<'static, Postgres>, ErrorAlmacen> {
        let mut tx = self.pool.begin().await.map_err(error_almacen)?;
        sqlx::query(SQL_TRABAJADOR)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        Ok(tx)
    }

    /// Corre un `UPDATE` de una sola fila del trabajador y dice si la tocó (si no, otro trabajador ya retomó el envío).
    async fn aplicar(&self, consulta: Consulta) -> Result<bool, ErrorAlmacen> {
        let mut tx = self.transaccion_del_trabajador().await?;
        let tocadas = consulta
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?
            .rows_affected();
        tx.commit().await.map_err(error_almacen)?;
        Ok(tocadas == 1)
    }
}

/// Un `UPDATE` ya armado con sus datos.
type Consulta = sqlx::query::Query<'static, Postgres, sqlx::postgres::PgArguments>;

/// El `UPDATE` de un envío tomado: el id y los intentos con que se tomó (el candado) ya van puestos como `$1` y `$2`.
fn sobre(sql: &'static str, envio: &Envio) -> Result<Consulta, ErrorAlmacen> {
    Ok(sqlx::query(sql)
        .bind(envio.id().valor())
        .bind(intentos_i32(envio)?))
}

/// Los intentos como el `integer` de la base.
fn intentos_i32(envio: &Envio) -> Result<i32, ErrorAlmacen> {
    i32::try_from(envio.intentos()).map_err(|_| ErrorAlmacen::Interno("intentos fuera de rango".into()))
}

impl GuardarEnvio for EnviosPg {
    /// En la transacción de su empresa: un solo `INSERT … ON CONFLICT DO NOTHING RETURNING id`. Si la clave ya existe no
    /// inserta nada y, aunque dos pedidos lleguen a la vez, la restricción única deja pasar solo a uno.
    async fn encolar(&self, empresa: EmpresaId, nuevo: &NuevoEnvio) -> Result<Encolado, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let id: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO notificaciones.envios
                 (empresa_id, clave, destinatario_correo, destinatario_nombre, asunto, cuerpo)
             VALUES ($1, $2, $3, $4, $5, $6)
             ON CONFLICT ON CONSTRAINT envios_clave_unica DO NOTHING
             RETURNING id",
        )
        .bind(empresa.valor())
        .bind(nuevo.clave().como_texto())
        .bind(nuevo.correo().como_texto())
        .bind(nuevo.nombre().como_texto())
        .bind(nuevo.asunto().como_texto())
        .bind(nuevo.cuerpo().como_texto())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(if id.is_some() {
            Encolado::Nuevo
        } else {
            Encolado::YaEstaba
        })
    }
}

impl ColaDeEnvios for EnviosPg {
    /// Una transacción corta del trabajador con dos sentencias: falla los agotados ([`SQL_FALLAR_AGOTADOS`]) y toma el
    /// lote ([`SQL_TOMAR`]). El arriendo corre el próximo intento: mientras no venza, otro trabajador no ve la fila.
    async fn tomar_lote(
        &self,
        limite: u16,
        arriendo: Duration,
        politica: &PoliticaReintentos,
    ) -> Result<Vec<Envio>, ErrorAlmacen> {
        let tope = i32::try_from(politica.tope_intentos()).unwrap_or(i32::MAX);
        let mut tx = self.transaccion_del_trabajador().await?;
        let agotados = sqlx::query(SQL_FALLAR_AGOTADOS)
            .bind(tope)
            .bind(MOTIVO_SIN_INTENTOS)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?
            .rows_affected();
        let filas: Vec<FilaEnvio> = sqlx::query_as(SQL_TOMAR)
            .bind(i64::from(limite))
            .bind(arriendo.as_secs_f64())
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        // Una fila que no pasa la validación del dominio no tumba el lote: se marca fallida en esta misma transacción y las
        // demás siguen. Solo se dice su id y el campo roto, nunca el contenido.
        let mut envios = Vec::with_capacity(filas.len());
        for fila in filas {
            let (id, intentos) = (fila.id(), fila.intentos());
            match fila.a_envio() {
                Ok(envio) => envios.push(envio),
                Err(e) => {
                    tracing::error!(envio = %id, error = %e, "envío con un dato roto en la cola: pasa a fallido");
                    sqlx::query(SQL_FALLIDO)
                        .bind(id)
                        .bind(intentos)
                        .bind(MOTIVO_DATO_ROTO)
                        .execute(&mut *tx)
                        .await
                        .map_err(error_almacen)?;
                }
            }
        }
        tx.commit().await.map_err(error_almacen)?;
        if agotados > 0 {
            tracing::error!(
                agotados,
                "envíos que se tomaron sin confirmarse hasta agotar sus intentos: pasan a fallido"
            );
        }
        Ok(envios)
    }

    /// Aplica la decisión con el `UPDATE` que le toca ([`SQL_ENVIADO`], [`SQL_REINTENTAR`] o [`SQL_FALLIDO`]), todos con
    /// la condición de intentos: devuelve `false` si no tocó ninguna fila.
    async fn registrar(&self, envio: &Envio, decision: &Decision) -> Result<bool, ErrorAlmacen> {
        let consulta = match decision {
            Decision::Enviado => sobre(SQL_ENVIADO, envio)?,
            Decision::Reintentar { espera, motivo } => sobre(SQL_REINTENTAR, envio)?
                .bind(espera.as_secs_f64())
                .bind(motivo.como_texto().to_owned()),
            Decision::Fallido { motivo } => sobre(SQL_FALLIDO, envio)?.bind(motivo.como_texto().to_owned()),
        };
        self.aplicar(consulta).await
    }

    /// Lo deja disponible ya y sin gastar el intento, con [`SQL_SOLTAR`].
    async fn soltar(&self, envio: &Envio) -> Result<bool, ErrorAlmacen> {
        self.aplicar(sobre(SQL_SOLTAR, envio)?).await
    }
}
