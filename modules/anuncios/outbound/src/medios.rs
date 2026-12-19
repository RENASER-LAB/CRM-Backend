//! Lectura de medios por empresa y marca, limitada a la selección de la página.
use crate::LecturaAnunciosPg;
use anuncios_api::medios::{LeerMedios, Medios};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use plataforma::bd::{error_almacen, transaccion_de};
use uuid::Uuid;

impl LeerMedios for LecturaAnunciosPg {
    /// Una consulta trae videos autorizados en orden y referencias recientes sin URL externas.
    async fn medios(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        videos: &[Uuid],
    ) -> Result<Medios, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas=sqlx::query_as::<_,(Uuid,Option<Uuid>,Option<String>)>(
            "SELECT id, CASE WHEN tipo='video' THEN archivo_id END, CASE WHEN tipo='referencia' THEN nombre END
            FROM anuncios.recursos WHERE empresa_id=$1 AND marca_id=$2 AND tiene_permiso
            AND (permiso_vence_el IS NULL OR permiso_vence_el>=CURRENT_DATE)
            AND ((tipo='video' AND archivo_id IS NOT NULL AND id=ANY($3))
                OR (tipo='referencia' AND nombre ~ '^[a-zA-Z0-9_-]{1,100}$'))
            ORDER BY array_position($3,id), id DESC LIMIT 500")
            .bind(empresa.valor()).bind(marca.valor()).bind(videos)
            .fetch_all(&mut *tx).await.map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        let mut medios = Medios {
            videos: Vec::new(),
            referencias: Vec::new(),
        };
        for (id, archivo, referencia) in filas {
            if let Some(a) = archivo {
                medios.videos.push((id, a));
            }
            if let Some(r) = referencia
                && !medios.referencias.contains(&r)
            {
                medios.referencias.push(r);
            }
        }
        Ok(medios)
    }
}
