//! Lo que comparten la escritura y la cola de salida: la fila de un destino y cómo se lee. No es del lado de las consultas
//! (las vistas tienen sus propias filas en `lectura.rs`).

use kernel::{CanalId, ErrorAlmacen};
use publicaciones_application::ports::outbound::{DestinoGuardado, DestinoId};
use publicaciones_domain::{EstadoDestino, Ubicacion};
use time::OffsetDateTime;
use uuid::Uuid;

/// Los destinos de una publicación, en el orden en que se crearon.
pub(crate) const SQL_DESTINOS: &str = "SELECT id, canal_id, ubicacion, estado, programada_para
    FROM publicaciones.publicacion_destinos WHERE empresa_id = $1 AND publicacion_id = $2 ORDER BY id";

/// La fila de un destino.
#[derive(sqlx::FromRow)]
pub(crate) struct FilaDestino {
    id: Uuid,
    canal_id: Uuid,
    ubicacion: String,
    estado: String,
    programada_para: Option<OffsetDateTime>,
}

impl FilaDestino {
    /// La fila como destino guardado; un texto desconocido es un error del almacén (la base lo impide con su CHECK).
    pub(crate) fn a_guardado(self) -> Result<DestinoGuardado, ErrorAlmacen> {
        Ok(DestinoGuardado {
            id: DestinoId::desde(self.id),
            canal: CanalId::desde(self.canal_id),
            ubicacion: Ubicacion::desde_texto(&self.ubicacion)
                .map_err(|_| ErrorAlmacen::Interno("ubicación desconocida en la base".into()))?,
            estado: EstadoDestino::desde_texto(&self.estado)
                .map_err(|_| ErrorAlmacen::Interno("estado de destino desconocido en la base".into()))?,
            programada_para: self.programada_para,
        })
    }
}
