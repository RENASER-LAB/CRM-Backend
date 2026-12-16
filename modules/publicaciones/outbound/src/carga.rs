//! Cargar una publicación como entidad del dominio: la fila, sus láminas y sus hashtags en la misma transacción de su empresa.
//! La usan [`CargarPublicacion`] y, con el bloqueo de la fila, [`DejarPorAprobar`](crate::EscrituraPublicacionesPg) y la
//! asignación de imágenes en `escritura.rs`.

use crate::escritura::EscrituraPublicacionesPg;
use crate::filas::{FilaLamina, FilaPublicacion};
use kernel::{EmpresaId, ErrorAlmacen};
use plataforma::bd::{error_almacen, transaccion_de};
use publicaciones_application::ports::outbound::{CargarPublicacion, PublicacionCargada, PublicacionId};
use sqlx::{Postgres, Transaction};

/// La publicación, con o sin la fila bloqueada hasta el final de la transacción (`FOR UPDATE`).
const SQL_PUBLICACION: &str =
    "SELECT id, empresa_id, marca_id, autor_id, campana_id, formato, proporcion, titulo, texto, estado
    FROM publicaciones.publicaciones WHERE empresa_id = $1 AND id = $2";
const SQL_PUBLICACION_BLOQUEADA: &str =
    "SELECT id, empresa_id, marca_id, autor_id, campana_id, formato, proporcion, titulo, texto, estado
    FROM publicaciones.publicaciones WHERE empresa_id = $1 AND id = $2 FOR UPDATE";

/// Las láminas de la publicación, en orden.
const SQL_LAMINAS: &str = "SELECT orden, archivo_id, titulo FROM publicaciones.publicacion_laminas
    WHERE empresa_id = $1 AND publicacion_id = $2 ORDER BY orden";

/// Los hashtags de la publicación, en su orden.
const SQL_HASHTAGS: &str = "SELECT hashtag FROM publicaciones.publicacion_hashtags
    WHERE empresa_id = $1 AND publicacion_id = $2 ORDER BY orden";

/// Carga la publicación dentro de la transacción dada. Con `bloquear`, la fila queda bloqueada hasta el final de la
/// transacción (`FOR UPDATE`): quien la va a cambiar no compite con otro pedido. `None` si no existe o es de otra empresa.
pub(crate) async fn cargar_en(
    tx: &mut Transaction<'static, Postgres>,
    empresa: EmpresaId,
    id: PublicacionId,
    bloquear: bool,
) -> Result<Option<PublicacionCargada>, ErrorAlmacen> {
    let sql = if bloquear {
        SQL_PUBLICACION_BLOQUEADA
    } else {
        SQL_PUBLICACION
    };
    let fila: Option<FilaPublicacion> = sqlx::query_as(sql)
        .bind(empresa.valor())
        .bind(id.valor())
        .fetch_optional(&mut **tx)
        .await
        .map_err(error_almacen)?;
    let Some(fila) = fila else { return Ok(None) };
    let laminas: Vec<FilaLamina> = sqlx::query_as(SQL_LAMINAS)
        .bind(empresa.valor())
        .bind(id.valor())
        .fetch_all(&mut **tx)
        .await
        .map_err(error_almacen)?;
    let hashtags: Vec<String> = sqlx::query_scalar(SQL_HASHTAGS)
        .bind(empresa.valor())
        .bind(id.valor())
        .fetch_all(&mut **tx)
        .await
        .map_err(error_almacen)?;
    fila.a_cargada(laminas, &hashtags).map(Some)
}

impl CargarPublicacion for EscrituraPublicacionesPg {
    /// Abre la transacción de la empresa, carga con [`cargar_en`] sin bloquear y la cierra. La política `por_empresa` hace que
    /// la publicación de otra empresa no aparezca aunque se conozca su id.
    async fn cargar(
        &self,
        empresa: EmpresaId,
        id: PublicacionId,
    ) -> Result<Option<PublicacionCargada>, ErrorAlmacen> {
        let mut tx = transaccion_de(self.pool(), empresa).await?;
        let cargada = cargar_en(&mut tx, empresa, id, false).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(cargada)
    }
}
