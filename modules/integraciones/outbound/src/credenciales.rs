//! Lectura de las credenciales con la empresa fijada: la seguridad por fila y el filtro por empresa dicen lo mismo.

use integraciones_api::LeerCredencialMeta;
use kernel::{EmpresaId, ErrorAlmacen};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::PgPool;
use uuid::Uuid;

/// Las integraciones de una empresa en PostgreSQL.
#[derive(Clone)]
pub struct CredencialesPg {
    pool: PgPool,
}

impl CredencialesPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Busca una integración de Meta vigente por su id o por el de Meta. La usan los dos métodos de [`LeerCredencialMeta`].
    async fn vigente(
        &self,
        empresa: EmpresaId,
        id: Option<Uuid>,
        id_externo: Option<&str>,
    ) -> Result<Option<String>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let referencia = sqlx::query_scalar(
            "SELECT secreto_ref FROM integraciones.integraciones
             WHERE empresa_id=$1 AND (id=$2 OR id_externo=$3) AND proveedor='meta' AND estado='activa'
               AND (expira_en IS NULL OR expira_en>now())",
        )
        .bind(empresa.valor())
        .bind(id)
        .bind(id_externo)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(referencia)
    }
}

impl LeerCredencialMeta for CredencialesPg {
    async fn de_integracion(
        &self,
        empresa: EmpresaId,
        integracion: Uuid,
    ) -> Result<Option<String>, ErrorAlmacen> {
        self.vigente(empresa, Some(integracion), None).await
    }

    async fn de_id_externo(
        &self,
        empresa: EmpresaId,
        id_externo: &str,
    ) -> Result<Option<String>, ErrorAlmacen> {
        self.vigente(empresa, None, Some(id_externo)).await
    }
}
