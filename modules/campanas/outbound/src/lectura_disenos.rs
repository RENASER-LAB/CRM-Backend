//! El identificador del archivo procede exclusivamente del historial autorizado.
use archivos_api::{ArchivoId, LeerArchivo};
use campanas_application::disenos::{Diseno, EdicionVista, FormatoDiseno, Historial, LeerDisenos};
use kernel::{CampanaId, EmpresaId, ErrorAlmacen};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::{FromRow, PgPool};
use std::sync::Arc;
use time::OffsetDateTime;
use uuid::Uuid;

pub struct HistorialPg<F> {
    pub pool: PgPool,
    pub archivos: Option<Arc<F>>,
}

#[derive(FromRow)]
struct Fila {
    version: i32,
    edicion_id: Option<Uuid>,
    id: Option<Uuid>,
    nombre: Option<String>,
    origen: Option<String>,
    formato: Option<String>,
    creado_en: Option<OffsetDateTime>,
    en_edicion: Option<bool>,
    publicado: Option<bool>,
}

impl<F: LeerArchivo> LeerDisenos for HistorialPg<F> {
    /// El LEFT JOIN conserva versión y edición incluso antes de guardar el primer diseño.
    async fn historial(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        producto: Uuid,
    ) -> Result<Option<Historial>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas=sqlx::query_as::<_,Fila>(
            "SELECT c.version,l.archivo_id AS edicion_id,d.id,d.nombre,d.origen,d.formato,d.creado_en,
                    d.archivo_id=l.archivo_id AS en_edicion,d.archivo_id=l.archivo_aprobado_id AS publicado
             FROM campanas.campanas c LEFT JOIN campanas.landings l ON (l.empresa_id,l.campana_id)=(c.empresa_id,c.id)
             LEFT JOIN campanas.landing_disenos d ON (d.empresa_id,d.campana_id)=(c.empresa_id,c.id)
             WHERE c.empresa_id=$1 AND c.id=$2 AND c.producto_id=$3 ORDER BY d.creado_en DESC,d.id DESC")
            .bind(empresa.valor()).bind(campana.valor()).bind(producto).fetch_all(&mut *tx).await.map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        let Some(f) = filas.first() else { return Ok(None) };
        let edicion = EdicionVista {
            version: f.version,
            archivo: f.edicion_id,
        };
        let datos = filas
            .into_iter()
            .filter_map(|f| {
                Some(Diseno {
                    id: f.id?,
                    nombre: f.nombre?,
                    origen: f.origen?,
                    formato: f.formato?,
                    creado_en: f.creado_en?,
                    en_edicion: f.en_edicion.unwrap_or(false),
                    publicado: f.publicado.unwrap_or(false),
                })
            })
            .collect();
        Ok(Some(Historial { edicion, datos }))
    }

    /// Solo el kit admite vista. Las importaciones se descargan como adjuntos del tipo original.
    async fn descargar(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        producto: Uuid,
        diseno: Uuid,
        formato: FormatoDiseno,
    ) -> Result<Option<Vec<u8>>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let archivo = sqlx::query_as::<_, (Uuid, String, String)>(
            "SELECT d.archivo_id,d.origen,d.formato FROM campanas.landing_disenos d
             JOIN campanas.campanas c ON (d.empresa_id,d.campana_id)=(c.empresa_id,c.id)
             WHERE d.empresa_id=$1 AND d.campana_id=$2 AND c.producto_id=$3 AND d.id=$4",
        )
        .bind(empresa.valor())
        .bind(campana.valor())
        .bind(producto)
        .bind(diseno)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        let Some((id, origen, original)) = archivo else {
            return Ok(None);
        };
        let mime = match (origen.as_str(), original.as_str(), &formato) {
            ("generador", "zip", _) | ("subida", "zip", FormatoDiseno::Zip) => "application/zip",
            ("subida", "html", FormatoDiseno::Html) => "text/html",
            _ => return Ok(None),
        };
        let lector = self.archivos.as_ref().ok_or(ErrorAlmacen::NoDisponible)?;
        let Some(p) = lector
            .leer(empresa, ArchivoId::desde(id))
            .await?
            .filter(|p| p.tipo_mime == mime)
        else {
            return Ok(None);
        };
        if origen == "subida" {
            return Ok(Some(p.bytes));
        }
        Ok(match formato {
            FormatoDiseno::Html => {
                crate::recurso_web(p.bytes, p.tipo_mime, "index.html").map(|(html, _)| html)
            }
            FormatoDiseno::Vista => crate::paquete::vista_guardada(p.bytes),
            FormatoDiseno::Zip => Some(p.bytes),
        })
    }
}
