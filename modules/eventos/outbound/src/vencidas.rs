//! El buscador del trabajo que vence ofertas (020-E12): encuentra en TODAS las empresas las fechas con una oferta vencida sin
//! atender. Es lo único de eventos que ve más de una empresa, y solo ve `eventos.lista_espera`: usa una transacción del
//! trabajador, que fija `app.trabajador = 'eventos'` para que valga la política `del_trabajador_ver` (migración 0003, solo
//! lectura). Ofrecer después va por [`crate::EscrituraEventosPg`] con la transacción de cada empresa. Mismo mecanismo que
//! `notificaciones.envios` e `ia.ia_trabajos`.

use eventos_api::FechaEventoId;
use eventos_application::{BuscarOfertasVencidas, FechaConOfertaVencida};
use kernel::{EmpresaId, ErrorAlmacen};
use plataforma::bd::error_almacen;
use sqlx::PgPool;
use std::sync::{Arc, Mutex, PoisonError};
use time::OffsetDateTime;
use uuid::Uuid;

/// Fija `app.trabajador`, que es lo que lee la política `del_trabajador_ver` de `eventos.lista_espera`.
const SQL_TRABAJADOR: &str = "SELECT set_config('app.trabajador', 'eventos', true)";

/// El vencimiento más reciente de la fecha y las dos claves que desempatan en SQL_VENCIDAS.
type Cursor = (OffsetDateTime, Uuid, Uuid);

/// Cada vuelta empieza por las ofertas que vencieron hace menos. El lote siguiente continúa tras la última
/// fecha leída aunque nadie haya podido ofrecer sus cupos. El trabajador conserva acceso de solo lectura.
const SQL_VENCIDAS: &str = "WITH candidatas AS (
    SELECT max(ofrecido_hasta) FILTER (WHERE ofrecido_hasta <= $1) AS vencimiento, empresa_id, fecha_evento_id
    FROM eventos.lista_espera
    GROUP BY empresa_id, fecha_evento_id
    HAVING max(ofrecido_hasta) FILTER (WHERE ofrecido_hasta <= $1) > max(ofrecido_en)
    )
    SELECT vencimiento, empresa_id, fecha_evento_id FROM candidatas
    WHERE $3::timestamptz IS NULL OR vencimiento < $3
       OR (vencimiento = $3 AND (empresa_id, fecha_evento_id) > ($4::uuid, $5::uuid))
    ORDER BY vencimiento DESC, empresa_id, fecha_evento_id
    LIMIT $2";

/// El buscador sobre el pool de `crm_app`.
#[derive(Clone)]
pub struct OfertasVencidasPg {
    pool: PgPool,
    despues: Arc<Mutex<Option<Cursor>>>,
}

impl OfertasVencidasPg {
    /// Arma el buscador sobre el pool de la app.
    pub fn nuevo(pool: PgPool) -> Self {
        Self {
            pool,
            despues: Arc::default(),
        }
    }
}

impl BuscarOfertasVencidas for OfertasVencidasPg {
    /// Abre una transacción corta del trabajador, fija `app.trabajador` y lee las fechas con [`SQL_VENCIDAS`]. No escribe.
    async fn fechas_con_ofertas_vencidas(
        &self,
        ahora: OffsetDateTime,
        tope: u16,
    ) -> Result<Vec<FechaConOfertaVencida>, ErrorAlmacen> {
        let despues = *self.despues.lock().unwrap_or_else(PoisonError::into_inner);
        let mut tx = self.pool.begin().await.map_err(error_almacen)?;
        sqlx::query(SQL_TRABAJADOR)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let filas: Vec<Cursor> = sqlx::query_as(SQL_VENCIDAS)
            .bind(ahora)
            .bind(i64::from(tope))
            .bind(despues.map(|c| c.0))
            .bind(despues.map(|c| c.1))
            .bind(despues.map(|c| c.2))
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        // Solo avanzar después del commit. Un lote incompleto cierra la vuelta y otro lector puede haber avanzado ya.
        let mut cursor = self.despues.lock().unwrap_or_else(PoisonError::into_inner);
        if *cursor == despues && tope > 0 {
            *cursor = if filas.len() == usize::from(tope) {
                filas.last().copied()
            } else {
                None
            };
        }
        Ok(filas
            .into_iter()
            .map(|(_, empresa, fecha)| FechaConOfertaVencida {
                empresa: EmpresaId::desde(empresa),
                fecha: FechaEventoId::desde(fecha),
            })
            .collect())
    }
}
