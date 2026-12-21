//! Adaptador de salida de webhooks: la cola `eventos_salida` en PostgreSQL. Encolar y cerrar van con la empresa fijada
//! ([`transaccion_de`]); el trabajador recorre todas las empresas con `app.trabajador = 'webhooks'` (las políticas
//! `del_trabajador_*`), como la cola de IA y la de correo. Implementa `ColaDeSalida` (de `webhooks-api`) y `ColaDelTrabajador`.

use kernel::{EmpresaId, ErrorAlmacen};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use webhooks_api::{ColaDeSalida, EventoSalida, SalidaTomada, TipoSalida};
use webhooks_application::ColaDelTrabajador;

const SQL_TRABAJADOR: &str = "SELECT set_config('app.trabajador', 'webhooks', true)";
const SQL_ENCOLAR: &str =
    "INSERT INTO webhooks.eventos_salida AS previa (empresa_id, tipo, entidad_id, contenido, proximo_intento_en)
    VALUES ($1, $2, $3, $4::text::jsonb, now() + make_interval(secs => $5))
    ON CONFLICT ON CONSTRAINT eventos_salida_unico DO UPDATE
    SET contenido = EXCLUDED.contenido, proximo_intento_en = EXCLUDED.proximo_intento_en, intentos = 0, error = NULL
    WHERE previa.tipo = 'registro_completo' AND previa.enviado_en IS NULL AND previa.error = 'registro_nuevo'
    RETURNING id";
const SQL_CERRAR: &str = "UPDATE webhooks.eventos_salida
    SET enviado_en = CASE WHEN $5::text IS NULL THEN now() END, error = $5, contenido = $4::text::jsonb,
        proximo_intento_en = NULL
    WHERE empresa_id = $1 AND tipo = $2 AND entidad_id = $3 AND enviado_en IS NULL AND error IS NULL
      AND intentos = 0 AND contenido = $6::text::jsonb";
const SQL_TOMAR: &str = "WITH t AS (
        SELECT id FROM webhooks.eventos_salida
        WHERE enviado_en IS NULL AND error IS NULL AND tipo = ANY($1) AND proximo_intento_en <= $2
        ORDER BY proximo_intento_en, id LIMIT $3 FOR UPDATE SKIP LOCKED)
    UPDATE webhooks.eventos_salida e SET intentos = e.intentos + 1, proximo_intento_en = $2 + make_interval(secs => $4)
    FROM t WHERE e.id = t.id
    RETURNING e.id, e.empresa_id, e.tipo, e.entidad_id, e.contenido::text AS contenido, e.intentos";
// El intento identifica el arriendo. El contenido distingue el registro válido del teléfono rechazado (A59).
const SQL_HECHO: &str = "UPDATE webhooks.eventos_salida SET enviado_en = $4, contenido = $5::text::jsonb, proximo_intento_en = NULL
    WHERE id = $1 AND intentos = $2 AND contenido = $3::text::jsonb AND enviado_en IS NULL AND error IS NULL";
const SQL_IMPOSIBLE: &str =
    "UPDATE webhooks.eventos_salida SET error = $4, contenido = $5::text::jsonb, proximo_intento_en = NULL
    WHERE id = $1 AND intentos = $2 AND contenido = $3::text::jsonb AND enviado_en IS NULL AND error IS NULL";
const SQL_REINTENTAR: &str = "UPDATE webhooks.eventos_salida SET proximo_intento_en = $4
    WHERE id = $1 AND intentos = $2 AND contenido = $3::text::jsonb AND enviado_en IS NULL AND error IS NULL";
const SQL_PURGAR: &str = "SELECT webhooks.purgar_enviados($1)";

/// Las migraciones del módulo. Corren después de empresas.
pub fn migraciones() -> sqlx::migrate::Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "webhooks";

#[derive(FromRow)]
struct FilaTomada {
    id: Uuid,
    empresa_id: Uuid,
    tipo: String,
    entidad_id: Uuid,
    contenido: String,
    intentos: i16,
}

/// La cola de salida en PostgreSQL.
#[derive(Clone)]
pub struct ColaDeSalidaPg {
    pool: PgPool,
}

impl ColaDeSalidaPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Una transacción del trabajador (ve todas las empresas).
    async fn del_trabajador(&self) -> Result<Transaction<'static, Postgres>, ErrorAlmacen> {
        let mut tx = self.pool.begin().await.map_err(error_almacen)?;
        sqlx::query(SQL_TRABAJADOR)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        Ok(tx)
    }

    /// Aplica el resultado solo si la fila sigue siendo del intento que devolvió tomar.
    async fn cambiar(
        &self,
        sql: &'static str,
        fila: &SalidaTomada,
        a: Option<&str>,
        b: Option<&str>,
        t: Option<OffsetDateTime>,
    ) -> Result<(), ErrorAlmacen> {
        let mut tx = self.del_trabajador().await?;
        let mut q = sqlx::query(sql)
            .bind(fila.id)
            .bind(fila.intentos)
            .bind(&fila.contenido);
        if let Some(t) = t {
            q = q.bind(t);
        }
        if let Some(a) = a {
            q = q.bind(a);
        }
        if let Some(b) = b {
            q = q.bind(b);
        }
        q.execute(&mut *tx).await.map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)
    }
}

impl ColaDeSalida for ColaDeSalidaPg {
    /// Lee la fila original con la misma empresa que en encolar, también cuando ya terminó sin datos de contacto.
    async fn recuperacion(&self, empresa: EmpresaId, registro: Uuid) -> Result<Option<String>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let previa = sqlx::query_scalar(
            "SELECT contenido::text FROM webhooks.eventos_salida
             WHERE empresa_id = $1 AND tipo = $2 AND entidad_id = $3",
        )
        .bind(empresa.valor())
        .bind(webhooks_api::TipoSalida::RegistroCompleto.como_texto())
        .bind(registro)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(previa)
    }

    /// Solo una recuperación rechazada con registro_nuevo libera la clave para su teléfono original.
    async fn encolar(&self, e: &EventoSalida) -> Result<bool, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, e.empresa).await?;
        let id: Option<Uuid> = sqlx::query_scalar(SQL_ENCOLAR)
            .bind(e.empresa.valor())
            .bind(e.tipo.como_texto())
            .bind(e.entidad)
            .bind(&e.contenido)
            .bind(e.espera_segundos as f64)
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(id.is_some())
    }

    /// Si el pedido ya pasó al trabajador o corresponde a otro teléfono, el cierre HTTP llega tarde.
    async fn cerrar(
        &self,
        original: &EventoSalida,
        contenido: &str,
        error: Option<&'static str>,
    ) -> Result<(), ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, original.empresa).await?;
        sqlx::query(SQL_CERRAR)
            .bind(original.empresa.valor())
            .bind(original.tipo.como_texto())
            .bind(original.entidad)
            .bind(contenido)
            .bind(error)
            .bind(&original.contenido)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)
    }
}

impl ColaDelTrabajador for ColaDeSalidaPg {
    async fn tomar(
        &self,
        tipos: &[TipoSalida],
        limite: i64,
        ahora: OffsetDateTime,
        arriendo: Duration,
    ) -> Result<Vec<SalidaTomada>, ErrorAlmacen> {
        let tipos: Vec<&str> = tipos.iter().map(|t| t.como_texto()).collect();
        let mut tx = self.del_trabajador().await?;
        let filas: Vec<FilaTomada> = sqlx::query_as(SQL_TOMAR)
            .bind(&tipos)
            .bind(ahora)
            .bind(limite)
            .bind(arriendo.as_seconds_f64())
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        filas
            .into_iter()
            .map(|f| {
                Ok(SalidaTomada {
                    id: f.id,
                    empresa: EmpresaId::desde(f.empresa_id),
                    tipo: TipoSalida::desde_texto(&f.tipo)
                        .ok_or_else(|| ErrorAlmacen::Interno("tipo de salida desconocido".into()))?,
                    entidad: f.entidad_id,
                    contenido: f.contenido,
                    intentos: f.intentos,
                })
            })
            .collect()
    }

    /// Retira los datos personales del intento que terminó correctamente.
    async fn hecho(
        &self,
        fila: &SalidaTomada,
        contenido: &str,
        ahora: OffsetDateTime,
    ) -> Result<(), ErrorAlmacen> {
        self.cambiar(SQL_HECHO, fila, Some(contenido), None, Some(ahora))
            .await
    }

    /// Guarda el motivo definitivo del intento sin datos de contacto.
    async fn imposible(
        &self,
        fila: &SalidaTomada,
        motivo: &'static str,
        contenido: &str,
    ) -> Result<(), ErrorAlmacen> {
        self.cambiar(SQL_IMPOSIBLE, fila, Some(motivo), Some(contenido), None)
            .await
    }

    /// Reprograma la fila mientras el intento siga vigente.
    async fn reintentar(&self, fila: &SalidaTomada, cuando: OffsetDateTime) -> Result<(), ErrorAlmacen> {
        self.cambiar(SQL_REINTENTAR, fila, None, None, Some(cuando)).await
    }

    /// La base exige el plazo mínimo incluso si el reloj del trabajador se adelanta.
    async fn purgar(&self, antes: OffsetDateTime) -> Result<u64, ErrorAlmacen> {
        let mut tx = self.del_trabajador().await?;
        let borradas: i64 = sqlx::query_scalar(SQL_PURGAR)
            .bind(antes)
            .fetch_one(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        u64::try_from(borradas).map_err(|_| ErrorAlmacen::Interno("conteo de purga negativo".into()))
    }
}

mod avisos;
pub use avisos::{AvisosPg, CanalesPorApi, EmpresasPorApi, reprocesar_en};
