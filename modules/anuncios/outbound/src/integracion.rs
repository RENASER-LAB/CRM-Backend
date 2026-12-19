//! Solo para los adaptadores de Meta. La referencia nunca sale en las vistas de las cuentas.
use crate::LecturaAnunciosPg;
use anuncios_api::{CuentaAnunciosId, DestinoMeta, LeerDestinoMeta, LeerIntegracionMeta, RecursoId};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use plataforma::bd::{error_almacen, transaccion_de};
use uuid::Uuid;

impl LeerDestinoMeta for LecturaAnunciosPg {
    /// Para conversiones y estadísticas, resuelve en una consulta el Pixel y la integración de la cuenta.
    async fn destino_meta(
        &self,
        empresa: EmpresaId,
        cuenta: CuentaAnunciosId,
        pixel: Option<RecursoId>,
    ) -> Result<Option<DestinoMeta>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila = sqlx::query_as::<_, (Uuid, Option<Uuid>, String, String)>(
            "SELECT r.id, r.marca_id, r.texto, i.secreto_ref
             FROM anuncios.cuentas_anuncios c
             JOIN anuncios.integraciones i ON i.empresa_id=c.empresa_id AND i.id=c.integracion_id
             JOIN anuncios.recursos r ON r.empresa_id=c.empresa_id AND r.id=coalesce($3, c.pixel_recurso_id)
             WHERE c.empresa_id=$1 AND c.id=$2 AND c.estado='conectada' AND c.plataforma='meta'
               AND r.tipo='pixel_meta' AND r.texto IS NOT NULL
               AND i.proveedor='meta' AND i.estado='activa' AND (i.expira_en IS NULL OR i.expira_en>now())",
        )
        .bind(empresa.valor())
        .bind(cuenta.valor())
        .bind(pixel.map(RecursoId::valor))
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(fila.map(|(id, marca, id_meta, secreto_ref)| DestinoMeta {
            marca: marca.map(MarcaId::desde),
            pixel: RecursoId::desde(id),
            id_meta,
            secreto_ref,
        }))
    }
}

impl LeerIntegracionMeta for LecturaAnunciosPg {
    /// Busca el id de página verificado por Lead Ads con la misma seguridad por fila que destino_meta.
    async fn referencia_meta(
        &self,
        empresa: EmpresaId,
        pagina: &str,
    ) -> Result<Option<String>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let referencia = sqlx::query_scalar(
            "SELECT secreto_ref FROM anuncios.integraciones
             WHERE empresa_id=$1 AND id_externo=$2 AND proveedor='meta' AND estado='activa'
               AND (expira_en IS NULL OR expira_en>now())",
        )
        .bind(empresa.valor())
        .bind(pagina)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(referencia)
    }
}
