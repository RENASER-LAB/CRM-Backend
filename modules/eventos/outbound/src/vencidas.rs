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
use time::OffsetDateTime;
use uuid::Uuid;

/// Fija `app.trabajador`, que es lo que lee la política `del_trabajador_ver` de `eventos.lista_espera`.
const SQL_TRABAJADOR: &str = "SELECT set_config('app.trabajador', 'eventos', true)";

/// Las fechas donde alguna oferta venció a `$1` o antes y, desde ese vencimiento, no se hizo otra oferta en la fecha (si se
/// hizo, su `ofrecido_en` es posterior y la fecha ya se atendió). Primero las que vencieron hace menos; hasta `$2`.
const SQL_VENCIDAS: &str = "SELECT empresa_id, fecha_evento_id FROM eventos.lista_espera
    GROUP BY empresa_id, fecha_evento_id
    HAVING max(ofrecido_hasta) FILTER (WHERE ofrecido_hasta <= $1) > max(ofrecido_en)
    ORDER BY max(ofrecido_hasta) FILTER (WHERE ofrecido_hasta <= $1) DESC, empresa_id, fecha_evento_id
    LIMIT $2";

/// El buscador sobre el pool de `crm_app`.
#[derive(Clone)]
pub struct OfertasVencidasPg {
    pool: PgPool,
}

impl OfertasVencidasPg {
    /// Arma el buscador sobre el pool de la app.
    pub const fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl BuscarOfertasVencidas for OfertasVencidasPg {
    /// Abre una transacción corta del trabajador, fija `app.trabajador` y lee las fechas con [`SQL_VENCIDAS`]. No escribe.
    async fn fechas_con_ofertas_vencidas(
        &self,
        ahora: OffsetDateTime,
        tope: u16,
    ) -> Result<Vec<FechaConOfertaVencida>, ErrorAlmacen> {
        let mut tx = self.pool.begin().await.map_err(error_almacen)?;
        sqlx::query(SQL_TRABAJADOR)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let filas: Vec<(Uuid, Uuid)> = sqlx::query_as(SQL_VENCIDAS)
            .bind(ahora)
            .bind(i64::from(tope))
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(filas
            .into_iter()
            .map(|(empresa, fecha)| FechaConOfertaVencida {
                empresa: EmpresaId::desde(empresa),
                fecha: FechaEventoId::desde(fecha),
            })
            .collect())
    }
}
