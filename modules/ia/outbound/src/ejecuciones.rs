//! Las ejecuciones de IA y sus llamadas en PostgreSQL. Abrir y cerrar son dos transacciones cortas: mientras se espera al
//! proveedor no hay ninguna abierta (ARCH-06). Implementa `GuardarEjecucion`; lo usa `EjecutorIa`.

use ia_application::{CierreEjecucion, EjecucionId, GuardarEjecucion, NuevaEjecucion, ResultadoEjecucion};
use kernel::{EmpresaId, ErrorAlmacen};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::PgPool;
use uuid::Uuid;

/// Abre la ejecución en curso.
const SQL_ABRIR: &str =
    "INSERT INTO ia.ia_ejecuciones (empresa_id, trabajo_id, conexion_id, agente, modelo, estado, iniciada_en)
    VALUES ($1, NULL, $2, $3, $4, 'en_curso', $5)
    RETURNING id";

/// Cierra la ejecución con su resultado y su consumo; solo si sigue en curso. El costo llega como `float8` y se guarda como
/// `numeric(12,6)`.
const SQL_CERRAR: &str = "UPDATE ia.ia_ejecuciones
    SET estado = $3, tokens_entrada = $4, tokens_salida = $5, costo_usd = ($6::float8)::numeric(12,6),
        motivo_fallo = $7, terminada_en = $8
    WHERE empresa_id = $1 AND id = $2 AND estado = 'en_curso'";

/// La llamada al proveedor que compone la ejecución: la primera y única por ahora.
const SQL_LLAMADA: &str =
    "INSERT INTO ia.ia_llamadas (empresa_id, ejecucion_id, orden, herramienta, autorizada, resultado)
    VALUES ($1, $2, 1, $3, true, $4)";

/// Lo que se guarda en una columna `integer` si el consumo no cabe: el tope en vez de un error.
fn a_i32(valor: u64) -> i32 {
    i32::try_from(valor).unwrap_or(i32::MAX)
}

/// Las ejecuciones de IA que escribe el servicio.
#[derive(Clone)]
pub struct EscrituraEjecucionesPg {
    pool: PgPool,
}

impl EscrituraEjecucionesPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl GuardarEjecucion for EscrituraEjecucionesPg {
    /// Inserta la ejecución en curso con [`SQL_ABRIR`] y devuelve su id (lo genera la base).
    async fn abrir(&self, empresa: EmpresaId, nueva: &NuevaEjecucion) -> Result<EjecucionId, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let id: Uuid = sqlx::query_scalar(SQL_ABRIR)
            .bind(empresa.valor())
            .bind(nueva.conexion.valor())
            .bind(nueva.agente)
            .bind(&nueva.modelo)
            .bind(nueva.iniciada_en)
            .fetch_one(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(EjecucionId(id))
    }

    /// En una transacción: cierra la ejecución con [`SQL_CERRAR`] y anota su llamada con [`SQL_LLAMADA`] (`ok` o `error`
    /// según el resultado). Si la ejecución ya no estaba en curso, no anota nada más.
    async fn cerrar(
        &self,
        empresa: EmpresaId,
        ejecucion: EjecucionId,
        cierre: &CierreEjecucion,
    ) -> Result<(), ErrorAlmacen> {
        let (estado, motivo, resultado_llamada) = match cierre.resultado {
            ResultadoEjecucion::Terminada => ("terminada", None, "ok"),
            ResultadoEjecucion::Fallida(m) => ("fallida", Some(m.como_texto()), "error"),
        };
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let tocadas = sqlx::query(SQL_CERRAR)
            .bind(empresa.valor())
            .bind(ejecucion.0)
            .bind(estado)
            .bind(a_i32(cierre.tokens_entrada))
            .bind(a_i32(cierre.tokens_salida))
            .bind(cierre.costo_usd)
            .bind(motivo)
            .bind(cierre.terminada_en)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?
            .rows_affected();
        if tocadas == 1 {
            sqlx::query(SQL_LLAMADA)
                .bind(empresa.valor())
                .bind(ejecucion.0)
                .bind(cierre.herramienta)
                .bind(resultado_llamada)
                .execute(&mut *tx)
                .await
                .map_err(error_almacen)?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }
}
