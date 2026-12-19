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
        ponentes: &[Uuid],
    ) -> Result<Medios, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas =
            sqlx::query_as::<_, (Uuid, String, Option<Uuid>, String, Option<String>, Option<String>)>(
                "SELECT id,tipo,archivo_id,nombre,texto,detalle
            FROM anuncios.recursos WHERE empresa_id=$1 AND marca_id=$2 AND tiene_permiso
            AND (permiso_vence_el IS NULL OR permiso_vence_el>=CURRENT_DATE)
            AND ((tipo='video' AND archivo_id IS NOT NULL AND id=ANY($3))
                OR (tipo='ponente' AND id=ANY($4))
                OR (tipo='referencia' AND nombre ~ '^[a-zA-Z0-9_-]{1,100}$'))
            ORDER BY array_position($3,id),array_position($4,id),id DESC LIMIT 500",
            )
            .bind(empresa.valor())
            .bind(marca.valor())
            .bind(videos)
            .bind(ponentes)
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        let mut medios = Medios {
            ponentes: Vec::new(),
            videos: Vec::new(),
            referencias: Vec::new(),
        };
        for (id, tipo, archivo, nombre, texto, detalle) in filas {
            match tipo.as_str() {
                "ponente" => medios.ponentes.push(anuncios_api::Ponente {
                    id,
                    nombre,
                    texto,
                    detalle,
                }),
                "video" => {
                    if let Some(a) = archivo {
                        medios.videos.push((id, a));
                    }
                }
                "referencia" if !medios.referencias.contains(&nombre) => medios.referencias.push(nombre),
                _ => {}
            }
        }
        Ok(medios)
    }
}
