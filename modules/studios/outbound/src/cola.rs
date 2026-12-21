//! La cola de producciones del trabajador en PostgreSQL: tomar la siguiente con arriendo y `FOR UPDATE SKIP LOCKED` (041-R11) y
//! guardar su avance solo mientras siga siendo suya. El trabajador ve las producciones de todas las empresas solo en una
//! transacción que fija `app.trabajador = 'studios'` (política `del_trabajador_*`, el mismo mecanismo de `ia.ia_trabajos`).
//! Implementa [`ColaProducciones`]; la usa el procesador. Ningún paso lento corre con una transacción abierta (ARCH-06).

use crate::auditoria::{ENTIDAD_PRODUCCION, anotar};
use crate::filas::{FilaProduccion, SQL_PRODUCCION};
use kernel::{EmpresaId, ErrorAlmacen};
use plataforma::bd::{error_almacen, fijar_empresa};
use serde_json::json;
use sqlx::{FromRow, PgPool};
use studios_application::ports::outbound::{Arriendo, ColaProducciones, DatosAuditoria};
use studios_domain::Produccion;
use time::OffsetDateTime;
use uuid::Uuid;

/// Fija `app.trabajador`, que es lo que lee la política `del_trabajador_*`.
const SQL_TRABAJADOR: &str = "SELECT set_config('app.trabajador', 'studios', true)";
/// Toma la primera lista (pendiente sin espera, o procesando con el arriendo vencido) sin esperar a las bloqueadas.
const SQL_TOMAR: &str = "UPDATE studios.producciones SET estado = 'procesando', intento = intento + 1, arriendo_hasta = $2,
        espera_hasta = NULL, iniciado_en = coalesce(iniciado_en, $1), version = version + 1, actualizado_en = now()
    WHERE id = (SELECT id FROM studios.producciones
                WHERE (estado = 'pendiente' AND (espera_hasta IS NULL OR espera_hasta <= $1))
                   OR (estado = 'procesando' AND arriendo_hasta < $1)
                ORDER BY creado_en, id LIMIT 1 FOR UPDATE SKIP LOCKED)
    RETURNING id, empresa_id";
/// Guarda el avance solo si sigue procesando con el mismo intento.
const SQL_AVANCE: &str =
    "UPDATE studios.producciones SET estado = $4, etapa = $5, correcciones = $6, pasos = $7, tokens = $8,
        nota = $9, motivo_fallo = $10, skill_clave = $11, skill_version = $12, ruta_video = $13,
        arriendo_hasta = $14, espera_hasta = $15, reintentos = $16, version = version + 1, actualizado_en = now()
    WHERE empresa_id = $1 AND id = $2 AND estado = 'procesando' AND intento = $3";

/// La cola en PostgreSQL.
#[derive(Clone)]
pub struct ColaProduccionesPg {
    pool: PgPool,
}

impl ColaProduccionesPg {
    /// Usa el pool de `crm_app` que arma `apps/api`.
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Lo que devuelve la toma: a qué producción y empresa le tocó.
#[derive(FromRow)]
struct Tomada {
    id: Uuid,
    empresa_id: Uuid,
}

impl ColaProducciones for ColaProduccionesPg {
    /// En una transacción corta del trabajador: `SQL_TOMAR`, luego fija la empresa de la producción tomada y la lee completa
    /// con sus materiales. El arriendo corre hasta `arriendo_hasta`: mientras no venza, otro trabajador no la ve.
    async fn tomar_siguiente(
        &self,
        ahora: OffsetDateTime,
        arriendo_hasta: OffsetDateTime,
    ) -> Result<Option<Produccion>, ErrorAlmacen> {
        let mut tx = self.pool.begin().await.map_err(error_almacen)?;
        sqlx::query(SQL_TRABAJADOR)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let tomada: Option<Tomada> = sqlx::query_as(SQL_TOMAR)
            .bind(ahora)
            .bind(arriendo_hasta)
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let Some(t) = tomada else {
            tx.commit().await.map_err(error_almacen)?;
            return Ok(None);
        };
        fijar_empresa(&mut tx, EmpresaId::desde(t.empresa_id)).await?;
        let fila: FilaProduccion = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "{SQL_PRODUCCION} WHERE p.empresa_id = $1 AND p.id = $2"
        )))
        .bind(t.empresa_id)
        .bind(t.id)
        .fetch_one(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        fila.a_produccion().map(Some)
    }

    /// `SQL_AVANCE` en la transacción de la empresa, con su auditoría si el estado cambió. Sin fila tocada (la cancelaron o se
    /// venció el arriendo) devuelve `false` y no escribe nada.
    async fn guardar_avance(
        &self,
        p: &Produccion,
        arriendo: Arriendo,
        auditoria: Option<&DatosAuditoria>,
    ) -> Result<bool, ErrorAlmacen> {
        let (renovar, esperar) = match arriendo {
            Arriendo::Renovar(h) => (Some(h), None),
            Arriendo::Soltar => (None, None),
            Arriendo::Esperar(h) => (None, Some(h)),
        };
        let mut tx = plataforma::bd::transaccion_de(&self.pool, p.empresa()).await?;
        let g = p.guardada();
        let tocadas = sqlx::query(SQL_AVANCE)
            .bind(p.empresa().valor())
            .bind(p.id())
            .bind(i16::try_from(p.intento()).unwrap_or(i16::MAX))
            .bind(p.estado().como_texto())
            .bind(p.etapa().como_texto())
            .bind(i16::from(p.correcciones()))
            .bind(i16::try_from(p.pasos()).unwrap_or(i16::MAX))
            .bind(i64::try_from(p.tokens()).unwrap_or(i64::MAX))
            .bind(p.nota())
            .bind(p.motivo_fallo())
            .bind(g.skill.as_ref().map(|s| s.0.as_str()))
            .bind(g.skill.as_ref().map(|s| s.1.as_str()))
            .bind(p.ruta_video())
            .bind(renovar)
            .bind(esperar)
            .bind(i16::from(p.reintentos()))
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?
            .rows_affected();
        if tocadas != 1 {
            return Ok(false);
        }
        if let Some(a) = auditoria {
            let cambios =
                json!({"despues": {"estado": p.estado().como_texto(), "etapa": p.etapa().como_texto()}});
            anotar(&mut tx, p.empresa(), a, ENTIDAD_PRODUCCION, p.id(), cambios).await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(true)
    }
}
