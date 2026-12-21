//! Solo para los adaptadores de Meta. La referencia nunca sale en las vistas de las cuentas.
use anuncios_api::{CuentaAnunciosId, DestinoMeta, LeerDestinoMeta, RecursoId};
use anuncios_application::pixel::{CuentaMeta, LeerCuentaMeta};
use integraciones_api::LeerCredencialMeta;
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::PgPool;
use uuid::Uuid;

/// Une la cuenta de anuncios con la credencial vigente de su integración, que se pide por la API de integraciones (ARCH-04).
#[derive(Clone)]
pub struct DestinosMetaPg<I> {
    pool: PgPool,
    integraciones: I,
}

impl<I: LeerCredencialMeta> DestinosMetaPg<I> {
    pub fn nuevo(pool: PgPool, integraciones: I) -> Self {
        Self { pool, integraciones }
    }
}

impl<I: LeerCredencialMeta> LeerDestinoMeta for DestinosMetaPg<I> {
    /// Para conversiones y estadísticas: primero el Pixel y la integración de la cuenta; luego, su referencia vigente.
    async fn destino_meta(
        &self,
        empresa: EmpresaId,
        cuenta: CuentaAnunciosId,
        pixel: Option<RecursoId>,
    ) -> Result<Option<DestinoMeta>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila = sqlx::query_as::<_, (Uuid, Option<Uuid>, String, Uuid)>(
            "SELECT r.id, r.marca_id, r.texto, c.integracion_id
             FROM anuncios.cuentas_anuncios c
             JOIN anuncios.recursos r ON r.empresa_id=c.empresa_id AND r.id=coalesce($3, c.pixel_recurso_id)
             WHERE c.empresa_id=$1 AND c.id=$2 AND c.estado='conectada' AND c.plataforma='meta'
               AND c.integracion_id IS NOT NULL AND r.tipo='pixel_meta' AND r.texto IS NOT NULL",
        )
        .bind(empresa.valor())
        .bind(cuenta.valor())
        .bind(pixel.map(RecursoId::valor))
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        let Some((id, marca, id_meta, integracion)) = fila else {
            return Ok(None);
        };
        let referencia = self.integraciones.de_integracion(empresa, integracion).await?;
        Ok(referencia.map(|secreto_ref| DestinoMeta {
            marca: marca.map(MarcaId::desde),
            pixel: RecursoId::desde(id),
            id_meta,
            secreto_ref,
        }))
    }
}

impl<I: LeerCredencialMeta> LeerCuentaMeta for DestinosMetaPg<I> {
    /// La integración se comprueba incluso para una lista que sigue en caché.
    async fn integrada(
        &self,
        empresa: EmpresaId,
        cuenta: CuentaAnunciosId,
    ) -> Result<Option<CuentaMeta>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila = sqlx::query_as::<_, (String, Uuid)>(
            "SELECT id_externo, integracion_id FROM anuncios.cuentas_anuncios
             WHERE empresa_id=$1 AND id=$2 AND estado='conectada' AND plataforma='meta' AND integracion_id IS NOT NULL",
        )
        .bind(empresa.valor())
        .bind(cuenta.valor())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        let Some((id_externo, integracion)) = fila else {
            return Ok(None);
        };
        let referencia = self.integraciones.de_integracion(empresa, integracion).await?;
        Ok(referencia.map(|secreto_ref| CuentaMeta {
            empresa,
            cuenta,
            id_externo,
            secreto_ref,
        }))
    }
}
