//! La comprobación automática comparte las condiciones de publicación y la auditoría de los pasos manuales.
use crate::{auditoria::anotar, escritura::SQL_PUBLICAR_LANDING, filas::etapas_de_json};
use anuncios_api::{CuentaAnunciosId, EstadoPixel, MedirPixel, PedidoPixel, RecursoId};
use campanas_application::{GuardarComprobacionPixel, MedicionPixel, PaginaPixel, ResultadoPixel};
use campanas_domain::nombre_de_etapa;
use kernel::{Autor, CampanaId, EmpresaId, ErrorAlmacen, MarcaId};
use plataforma::bd::{error_almacen, transaccion_de};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use std::{sync::Arc, time::Duration};
use time::OffsetDateTime;
use uuid::Uuid;

pub struct PaginasPixelPg(pub PgPool);
pub struct PixelPorApi<A>(pub Arc<A>);

#[derive(FromRow)]
struct Fila {
    id: Uuid,
    producto_id: Uuid,
    cuenta_anuncios_id: Uuid,
    pixel_recurso_id: Option<Uuid>,
    version: i32,
    aprobada: OffsetDateTime,
    prefijo_eventos: String,
    etapas: String,
}

impl Fila {
    /// La entrada se identifica por el disparador de la página, no por un nombre fijo.
    fn pagina(self, empresa: EmpresaId) -> Result<PaginaPixel, ErrorAlmacen> {
        let entradas = etapas_de_json(&self.etapas)?
            .into_iter()
            .filter(|e| e.disparador == "entro")
            .map(|e| nombre_de_etapa(&self.prefijo_eventos, &e.nombre))
            .collect();
        Ok(PaginaPixel {
            empresa,
            campana: CampanaId::desde(self.id),
            producto: self.producto_id,
            cuenta: self.cuenta_anuncios_id,
            pixel: self.pixel_recurso_id,
            version: self.version,
            aprobada: self.aprobada,
            entradas,
        })
    }
}

impl GuardarComprobacionPixel for PaginasPixelPg {
    /// El cursor acota la memoria incluso si muchas campañas comparten el mismo Pixel.
    async fn aprobadas(
        &self,
        empresa: EmpresaId,
        una: Option<CampanaId>,
        despues: Option<CampanaId>,
    ) -> Result<Vec<PaginaPixel>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.0, empresa).await?;
        let filas=sqlx::query_as::<_,Fila>(
            "SELECT c.id,c.producto_id,c.cuenta_anuncios_id,c.version,l.pixel_recurso_id,
               p.completado_en AS aprobada,l.prefijo_eventos,l.etapas::text AS etapas
             FROM campanas.campanas c JOIN campanas.landings l ON l.empresa_id=c.empresa_id AND l.campana_id=c.id
             JOIN campanas.landing_pasos p ON p.empresa_id=l.empresa_id AND p.campana_id=l.campana_id
             WHERE c.empresa_id=$1 AND c.estado<>'terminada' AND c.cuenta_anuncios_id IS NOT NULL
               AND l.archivo_aprobado_id=l.archivo_id AND p.paso='aprobar'
               AND (l.origen IS DISTINCT FROM 'generador' OR p.completado_en >= l.revisada_en) AND l.prefijo_eventos IS NOT NULL
               AND ($2::uuid IS NULL OR c.id=$2) AND ($3::uuid IS NULL OR c.id>$3) ORDER BY c.id LIMIT 50")
            .bind(empresa.valor()).bind(una.map(CampanaId::valor)).bind(despues.map(CampanaId::valor))
            .fetch_all(&mut *tx).await.map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        filas.into_iter().map(|f| f.pagina(empresa)).collect()
    }

    /// Descarta resultados tardíos de una campaña editada o reaprobada, sin duplicar la auditoría.
    async fn comprobar(&self, pagina: &PaginaPixel) -> Result<(), ErrorAlmacen> {
        let mut tx = transaccion_de(&self.0, pagina.empresa).await?;
        let ahora = OffsetDateTime::now_utc();
        let cambio = sqlx::query(
            "UPDATE campanas.landings l SET meta_visto_en=$3, meta_visto_por=NULL
             FROM campanas.campanas c, campanas.landing_pasos p
             WHERE l.empresa_id=$1 AND l.campana_id=$2 AND l.archivo_aprobado_id=l.archivo_id
               AND c.empresa_id=$1 AND c.id=$2 AND c.version=$4 AND c.estado<>'terminada'
               AND p.empresa_id=$1 AND p.campana_id=$2 AND p.paso='aprobar'
               AND (l.origen IS DISTINCT FROM 'generador' OR p.completado_en >= l.revisada_en) AND p.completado_en=$5
               AND (l.meta_visto_en IS NULL OR l.meta_visto_en<p.completado_en)",
        )
        .bind(pagina.empresa.valor())
        .bind(pagina.campana.valor())
        .bind(ahora)
        .bind(pagina.version)
        .bind(pagina.aprobada)
        .execute(&mut *tx)
        .await
        .map_err(error_almacen)?;
        if cambio.rows_affected() > 0 {
            sqlx::query(SQL_PUBLICAR_LANDING)
                .bind(pagina.empresa.valor())
                .bind(pagina.campana.valor())
                .bind(ahora)
                .execute(&mut *tx)
                .await
                .map_err(error_almacen)?;
            anotar(
                &mut tx,
                &Autor::sistema(),
                pagina.empresa,
                "comprobar",
                pagina.campana.valor(),
                Value::Null,
                json!({"clave":"meta"}),
            )
            .await?;
        }
        tx.commit().await.map_err(error_almacen)
    }
}

impl<A: MedirPixel> MedicionPixel for PixelPorApi<A> {
    /// Anuncios resuelve el Pixel de la cuenta cuando la página no seleccionó otro.
    async fn medir(
        &self,
        pagina: &PaginaPixel,
        marca_producto: MarcaId,
        espera: Duration,
    ) -> Result<ResultadoPixel, ErrorAlmacen> {
        let (estado, comprobado) = self
            .0
            .medir(PedidoPixel {
                marca_producto,
                empresa: pagina.empresa,
                cuenta: CuentaAnunciosId::desde(pagina.cuenta),
                pixel: pagina.pixel.map(RecursoId::desde),
                entradas: pagina.entradas.clone(),
                espera,
                aprobado_us: i64::try_from(pagina.aprobada.unix_timestamp_nanos() / 1000)
                    .map_err(|_| ErrorAlmacen::Interno("fecha de aprobación fuera de rango".into()))?,
            })
            .await?;
        let estado = match estado {
            EstadoPixel::Actualizado => "actualizado",
            EstadoPixel::Omitido => "omitido",
            EstadoPixel::SinIntegracion => "sin_integracion",
            EstadoPixel::Fallo => "fallo",
        };
        Ok(ResultadoPixel { estado, comprobado })
    }
}
