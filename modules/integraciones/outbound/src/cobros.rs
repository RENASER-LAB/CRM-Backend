//! Los datos con que cobra una marca sin pasarela, con la empresa fijada (seguridad por fila).

use integraciones_api::{CobroGuardado, LeerCobroGuardado};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::PgPool;

/// Los cobros directos de una empresa en PostgreSQL.
#[derive(Clone)]
pub struct CobrosPg {
    pool: PgPool,
}

impl CobrosPg {
    /// Arma el adaptador sobre el pool de `crm_app`; lo crea `apps/api`.
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl LeerCobroGuardado for CobrosPg {
    /// La fila activa de la marca antes que la de la empresa, en una sola consulta.
    async fn cobro_de(
        &self,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
    ) -> Result<Option<CobroGuardado>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        // `datos` sale como texto: el feature `json` de SQLx no está aprobado.
        let fila: Option<(String, Vec<String>)> = sqlx::query_as(
            "SELECT datos::text, medios FROM integraciones.integraciones
             WHERE empresa_id = $1 AND proveedor = 'cobro_directo' AND estado = 'activa'
               AND (marca_id = $2 OR marca_id IS NULL)
             ORDER BY marca_id NULLS LAST LIMIT 1",
        )
        .bind(empresa.valor())
        .bind(marca.map(MarcaId::valor))
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        fila.map(|(datos, medios)| {
            let datos = serde_json::from_str(&datos)
                .map_err(|e| ErrorAlmacen::Interno(format!("datos de cobro ilegibles: {e}")))?;
            Ok(CobroGuardado { datos, medios })
        })
        .transpose()
    }
}
