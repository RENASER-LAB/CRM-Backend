//! El lado de consultas del adaptador de PostgreSQL: SQL directo que arma la vista, sin pasar por la entidad del dominio.
//! Cada lectura corre en una transacción fijada a su empresa ([`transaccion_de`]), con la misma seguridad por fila que
//! al escribir. Implementa [`LeerRegistro`]. No cambia nada (lo vigila `architecture-tests`).

use archivos_api::ArchivoId;
use archivos_application::ArchivoVista;
use archivos_application::ports::outbound::LeerRegistro;
use archivos_domain::{Huella, TipoMime};
use kernel::{EmpresaId, ErrorAlmacen};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

/// Lectura de archivos en PostgreSQL.
#[derive(Clone)]
pub struct LecturaArchivosPg {
    pool: PgPool,
}

impl LecturaArchivosPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Lo que la vista necesita de la fila.
#[derive(FromRow)]
struct FilaVista {
    id: Uuid,
    tipo_mime: String,
    bytes: i64,
    huella: String,
}

impl FilaVista {
    /// Vuelve a validar el tipo y la huella que trae la base. Un dato roto es un error interno con el id y el campo.
    fn a_vista(self) -> Result<ArchivoVista, ErrorAlmacen> {
        let roto =
            |campo: &str| ErrorAlmacen::Interno(format!("archivo {} con un dato roto en {campo}", self.id));
        Ok(ArchivoVista {
            id: ArchivoId::desde(self.id),
            tipo: TipoMime::desde_texto(&self.tipo_mime).map_err(|e| roto(e.campo))?,
            huella: Huella::desde_texto(&self.huella).map_err(|e| roto(e.campo))?,
            bytes: u64::try_from(self.bytes).map_err(|_| roto("bytes"))?,
        })
    }
}

impl LeerRegistro for LecturaArchivosPg {
    /// Un `SELECT` por el id en una transacción fijada a la empresa: con la política `por_empresa`, el archivo de otra
    /// empresa no aparece aunque se conozca su id.
    async fn por_id(&self, empresa: EmpresaId, id: ArchivoId) -> Result<Option<ArchivoVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaVista> = sqlx::query_as(
            "SELECT id, tipo_mime, bytes, huella FROM archivos.archivos WHERE empresa_id = $1 AND id = $2",
        )
        .bind(empresa.valor())
        .bind(id.valor())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        fila.map(FilaVista::a_vista).transpose()
    }
}
