//! Cambiar el estado de una conexión (sin cupo, vencida, activa de nuevo) en PostgreSQL. El cambio y su fila de auditoría
//! (actor «sistema») van en la misma transacción de la empresa. Implementa `GuardarConexion`; lo usa `EjecutorIa`.

use crate::auditoria::{self, CambioDelSistema};
use ia_application::{CambioConexion, GuardarConexion};
use kernel::{EmpresaId, ErrorAlmacen};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::PgPool;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// Cambia el estado solo si la conexión sigue en el estado con que se leyó (nadie la cambió antes).
const SQL_CAMBIAR: &str = "UPDATE ia.conexiones_ia
    SET estado = $3, cupo_vuelve_en = $4
    WHERE empresa_id = $1 AND id = $2 AND estado = $5";

/// Las conexiones de IA que escribe el servicio.
#[derive(Clone)]
pub struct EscrituraConexionesPg {
    pool: PgPool,
}

impl EscrituraConexionesPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// La hora como texto ISO 8601 para el JSON de auditoría; `null` si no hay.
fn hora_json(hora: Option<OffsetDateTime>) -> serde_json::Value {
    hora.and_then(|h| h.format(&Rfc3339).ok())
        .map_or(serde_json::Value::Null, serde_json::Value::String)
}

/// El nombre de la acción de auditoría según el estado al que pasa la conexión.
fn accion_de(cambio: &CambioConexion) -> &'static str {
    use ia_domain::EstadoConexion::{Activa, SinCupo, Vencida};
    match cambio.despues {
        SinCupo => "conexion_ia_sin_cupo",
        Vencida => "conexion_ia_vencida",
        Activa => "conexion_ia_activada",
        _ => "conexion_ia_cambio_de_estado",
    }
}

impl GuardarConexion for EscrituraConexionesPg {
    /// En una transacción de la empresa: el `UPDATE` de [`SQL_CAMBIAR`] y, solo si tocó la fila, la auditoría con lo que
    /// cambió (estado y hora de vuelta, nunca la referencia del secreto). Devuelve `false` si la conexión ya estaba en otro
    /// estado.
    async fn cambiar_estado(&self, empresa: EmpresaId, cambio: CambioConexion) -> Result<bool, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let tocadas = sqlx::query(SQL_CAMBIAR)
            .bind(empresa.valor())
            .bind(cambio.conexion.valor())
            .bind(cambio.despues.como_texto())
            .bind(cambio.cupo_vuelve_en)
            .bind(cambio.antes.como_texto())
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?
            .rows_affected();
        if tocadas == 1 {
            let cambios = serde_json::json!({
                "antes": { "estado": cambio.antes.como_texto() },
                "despues": {
                    "estado": cambio.despues.como_texto(),
                    "cupo_vuelve_en": hora_json(cambio.cupo_vuelve_en),
                },
            });
            auditoria::registrar(
                &mut tx,
                empresa,
                &CambioDelSistema {
                    accion: accion_de(&cambio),
                    entidad: "conexion_ia",
                    entidad_id: cambio.conexion.valor(),
                    cambios: cambios.to_string(),
                },
            )
            .await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(tocadas == 1)
    }
}
