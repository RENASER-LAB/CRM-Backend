//! La cola de trabajos de IA en PostgreSQL. Cada operación es una transacción corta (ARCH-06). Encolar y registrar el
//! resultado usan la transacción de la empresa del trabajo ([`transaccion_de`]). Tomar necesita ver los trabajos de todas
//! las empresas: usa una transacción del trabajador, que fija `app.trabajador = 'ia'` para que valgan las políticas
//! `del_trabajador_*` de `ia.ia_trabajos` (solo ver y actualizar). Es el mismo mecanismo de `notificaciones.envios`.
//! Implementa `GuardarTrabajo` (encolar y vincular la publicación) y `ColaDeTrabajos`; los usa `ServicioColaIa`. Esta cola es la de
//! publicaciones (`para = 'publicacion'`); la de páginas y fotos de campaña, con su propio turno, está en `landings.rs`.

use ia_api::{ErrorVincular, TrabajoId, TrabajoTomado};
use ia_application::{ColaDeTrabajos, GuardarTrabajo, ResultadoCola};
use ia_domain::NuevoTrabajo;
use kernel::{EmpresaId, ErrorAlmacen};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use std::time::Duration;
use time::OffsetDateTime;
use uuid::Uuid;

/// Fija `app.trabajador`, que es lo que lee la política `del_trabajador_*`.
const SQL_TRABAJADOR: &str = "SELECT set_config('app.trabajador', 'ia', true)";

/// Encola sin duplicar: si la clave ya existe en la empresa no inserta nada. Nace de publicación y sin publicación: la conecta
/// [`SQL_VINCULAR`] cuando la entrega la crea.
const SQL_ENCOLAR: &str = "INSERT INTO ia.ia_trabajos
        (empresa_id, tarea, para, clave, entrada, estado, creado_en, actualizado_en)
    VALUES ($1, $2, 'publicacion', $3, $4::text::jsonb, 'en_cola', $5, $5)
    ON CONFLICT ON CONSTRAINT ia_trabajos_clave_unica DO NOTHING
    RETURNING id";
/// El trabajo que ya tenía esa clave.
const SQL_YA_EXISTE: &str =
    "SELECT id FROM ia.ia_trabajos WHERE para = 'publicacion' AND empresa_id = $1 AND clave = $2";
/// Llena la publicación del trabajo solo si sigue vacía: el `WHERE` es la idempotencia y el candado contra una segunda conexión.
const SQL_VINCULAR: &str = "UPDATE ia.ia_trabajos SET publicacion_id = $3, actualizado_en = $4
    WHERE empresa_id = $1 AND id = $2 AND para = 'publicacion' AND publicacion_id IS NULL";
/// La publicación que tiene hoy el trabajo (si es de publicación), para distinguir «ya la tenía» de «no existe».
const SQL_PUBLICACION_ACTUAL: &str =
    "SELECT publicacion_id FROM ia.ia_trabajos WHERE empresa_id = $1 AND id = $2 AND para = 'publicacion'";

/// Pasa a fallido el trabajo abandonado (su arriendo venció en curso) que ya se retomó `$2` veces: no se retoma otra vez.
const SQL_FALLAR_ABANDONADOS: &str = "UPDATE ia.ia_trabajos
    SET estado = 'fallido', motivo_fallo = 'otro', arrendado_hasta = NULL, terminado_en = $1, actualizado_en = $1
    WHERE para = 'publicacion' AND estado = 'en_curso' AND arrendado_hasta <= $1 AND abandonos >= $2";

/// Toma el siguiente: el `SELECT … FOR UPDATE SKIP LOCKED` escoge un trabajo listo que ningún otro trabajador tenga
/// bloqueado (en cola, esperando cupo cuya hora pasó, o en curso con el arriendo vencido) y el `UPDATE` lo arrienda en la
/// misma sentencia: lo deja en curso, sube el intento (el candado) y, si estaba en curso, cuenta un abandono.
const SQL_TOMAR: &str = "WITH siguiente AS (
        SELECT id FROM ia.ia_trabajos
        WHERE para = 'publicacion' AND (estado = 'en_cola'
           OR (estado = 'espera_cupo' AND siguiente_intento_en <= $1)
           OR (estado = 'en_curso' AND arrendado_hasta <= $1))
        ORDER BY creado_en, id
        LIMIT 1
        FOR UPDATE SKIP LOCKED)
    UPDATE ia.ia_trabajos t
    SET abandonos = t.abandonos + CASE WHEN t.estado = 'en_curso' THEN 1 ELSE 0 END,
        estado = 'en_curso', intentos = t.intentos + 1, siguiente_intento_en = NULL,
        arrendado_hasta = $1 + make_interval(secs => $2), actualizado_en = $1
    FROM siguiente s WHERE t.id = s.id
    RETURNING t.id, t.empresa_id, t.entrada::text AS entrada, t.intentos";

/// Los tres resultados de un intento. Todos exigen que el trabajo siga en curso y con el intento con que se tomó.
const SQL_TERMINADO: &str = "UPDATE ia.ia_trabajos
    SET estado = 'terminado', resultado = $4::text::jsonb, arrendado_hasta = NULL, terminado_en = $5, actualizado_en = $5
    WHERE para = 'publicacion' AND empresa_id = $1 AND id = $2 AND estado = 'en_curso' AND intentos = $3";
const SQL_FALLIDO: &str = "UPDATE ia.ia_trabajos
    SET estado = 'fallido', motivo_fallo = $4, arrendado_hasta = NULL, terminado_en = $5, actualizado_en = $5
    WHERE para = 'publicacion' AND empresa_id = $1 AND id = $2 AND estado = 'en_curso' AND intentos = $3";
const SQL_ESPERA_CUPO: &str = "UPDATE ia.ia_trabajos
    SET estado = 'espera_cupo', siguiente_intento_en = $4, arrendado_hasta = NULL, actualizado_en = $5
    WHERE para = 'publicacion' AND empresa_id = $1 AND id = $2 AND estado = 'en_curso' AND intentos = $3";

/// El trabajo recién tomado, tal como lo devuelve el `UPDATE … RETURNING`.
#[derive(FromRow)]
struct FilaTomada {
    id: Uuid,
    empresa_id: Uuid,
    entrada: String,
    intentos: i16,
}

/// La cola de trabajos de IA en PostgreSQL.
#[derive(Clone)]
pub struct EscrituraTrabajosPg {
    pool: PgPool,
}

impl EscrituraTrabajosPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Abre una transacción del trabajador: ve y actualiza los trabajos de todas las empresas, y nada más.
    async fn transaccion_del_trabajador(&self) -> Result<Transaction<'static, Postgres>, ErrorAlmacen> {
        let mut tx = self.pool.begin().await.map_err(error_almacen)?;
        sqlx::query(SQL_TRABAJADOR)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        Ok(tx)
    }
}

impl GuardarTrabajo for EscrituraTrabajosPg {
    /// En la transacción de su empresa: un `INSERT … ON CONFLICT DO NOTHING RETURNING id` ([`SQL_ENCOLAR`]). Si la clave ya
    /// existía lee el id del trabajo que la tenía ([`SQL_YA_EXISTE`]); aunque dos pedidos lleguen a la vez, la restricción
    /// única deja pasar solo a uno y el otro espera su confirmación y ve la fila.
    async fn encolar(
        &self,
        empresa: EmpresaId,
        nuevo: &NuevoTrabajo,
        ahora: OffsetDateTime,
    ) -> Result<TrabajoId, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let creado: Option<Uuid> = sqlx::query_scalar(SQL_ENCOLAR)
            .bind(empresa.valor())
            .bind(nuevo.tarea().como_texto())
            .bind(nuevo.clave())
            .bind(nuevo.entrada())
            .bind(ahora)
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let id = match creado {
            Some(id) => id,
            None => sqlx::query_scalar(SQL_YA_EXISTE)
                .bind(empresa.valor())
                .bind(nuevo.clave())
                .fetch_optional(&mut *tx)
                .await
                .map_err(error_almacen)?
                // La otra transacción que tenía la clave se deshizo: que quien llama reintente.
                .ok_or(ErrorAlmacen::NoDisponible)?,
        };
        tx.commit().await.map_err(error_almacen)?;
        Ok(TrabajoId::desde(id))
    }

    /// En la transacción de la empresa, un `UPDATE` que solo toca el trabajo de publicación que sigue vacío ([`SQL_VINCULAR`]).
    /// Sin fila tocada, lee cuál tiene ([`SQL_PUBLICACION_ACTUAL`]): la misma publicación es éxito (un reintento), otra es
    /// `YaVinculado` y ninguna fila es `TrabajoNoExiste`. Una publicación que no existe en la empresa la rechaza la clave
    /// foránea `ia_trabajos_publicacion` (23503) y sale como `PublicacionNoExiste`; la transacción se deshace sola al soltarla.
    async fn vincular_publicacion(
        &self,
        empresa: EmpresaId,
        trabajo: TrabajoId,
        publicacion: Uuid,
        ahora: OffsetDateTime,
    ) -> Result<(), ErrorVincular> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let tocadas = match sqlx::query(SQL_VINCULAR)
            .bind(empresa.valor())
            .bind(trabajo.valor())
            .bind(publicacion)
            .bind(ahora)
            .execute(&mut *tx)
            .await
        {
            Ok(r) => r.rows_affected(),
            Err(e)
                if e.as_database_error()
                    .is_some_and(|d| d.is_foreign_key_violation()) =>
            {
                return Err(ErrorVincular::PublicacionNoExiste);
            }
            Err(e) => return Err(error_almacen(e).into()),
        };
        if tocadas == 0 {
            let actual: Option<Option<Uuid>> = sqlx::query_scalar(SQL_PUBLICACION_ACTUAL)
                .bind(empresa.valor())
                .bind(trabajo.valor())
                .fetch_optional(&mut *tx)
                .await
                .map_err(error_almacen)?;
            return match actual {
                None => Err(ErrorVincular::TrabajoNoExiste),
                Some(Some(p)) if p == publicacion => Ok(()),
                Some(_) => Err(ErrorVincular::YaVinculado),
            };
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }
}

impl ColaDeTrabajos for EscrituraTrabajosPg {
    /// Una transacción corta del trabajador con dos sentencias: falla los abandonados ([`SQL_FALLAR_ABANDONADOS`]) y toma
    /// el siguiente ([`SQL_TOMAR`]). El arriendo corre `arrendado_hasta`: mientras no venza, otro trabajador no lo ve.
    async fn tomar_siguiente(
        &self,
        ahora: OffsetDateTime,
        arriendo: Duration,
        tope_abandonos: i16,
    ) -> Result<Option<TrabajoTomado>, ErrorAlmacen> {
        let mut tx = self.transaccion_del_trabajador().await?;
        let abandonados = sqlx::query(SQL_FALLAR_ABANDONADOS)
            .bind(ahora)
            .bind(tope_abandonos)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?
            .rows_affected();
        let fila: Option<FilaTomada> = sqlx::query_as(SQL_TOMAR)
            .bind(ahora)
            .bind(arriendo.as_secs_f64())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        if abandonados > 0 {
            tracing::error!(
                abandonados,
                "trabajos de IA abandonados más veces que el tope: pasan a fallido"
            );
        }
        Ok(fila.map(|f| TrabajoTomado {
            id: TrabajoId::desde(f.id),
            empresa: EmpresaId::desde(f.empresa_id),
            entrada: f.entrada,
            intento: f.intentos,
        }))
    }

    /// En la transacción de la empresa del trabajo, el `UPDATE` que toca ([`SQL_TERMINADO`], [`SQL_FALLIDO`] o
    /// [`SQL_ESPERA_CUPO`]), todos con la condición de estado e intento: devuelve `false` si no tocó ninguna fila.
    async fn registrar(
        &self,
        trabajo: &TrabajoTomado,
        resultado: &ResultadoCola,
        ahora: OffsetDateTime,
    ) -> Result<bool, ErrorAlmacen> {
        let base = |sql: &'static str| {
            sqlx::query(sql)
                .bind(trabajo.empresa.valor())
                .bind(trabajo.id.valor())
                .bind(trabajo.intento)
        };
        let consulta = match resultado {
            ResultadoCola::Terminado(json) => base(SQL_TERMINADO).bind(json.clone()).bind(ahora),
            ResultadoCola::Fallido(motivo) => base(SQL_FALLIDO).bind(motivo.como_texto()).bind(ahora),
            ResultadoCola::EsperaCupo(hasta) => base(SQL_ESPERA_CUPO).bind(*hasta).bind(ahora),
        };
        let mut tx = transaccion_de(&self.pool, trabajo.empresa).await?;
        let tocadas = consulta
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?
            .rows_affected();
        tx.commit().await.map_err(error_almacen)?;
        Ok(tocadas == 1)
    }
}

#[path = "landings.rs"]
mod landings;
