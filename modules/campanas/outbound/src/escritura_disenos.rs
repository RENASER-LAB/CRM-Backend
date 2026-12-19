//! La campaña y su landing se bloquean en el mismo orden que en la entrega de un diseño nuevo.
use super::{EscrituraCampanasPg, SQL_SUBIR_VERSION, candado};
use crate::auditoria::anotar;
use campanas_application::disenos::{AccionDiseno, CambioDiseno, GuardarDisenos, OrigenDiseno, TipoDiseno};
use campanas_application::{ErrorGuardar, EstadoCampana};
use kernel::{Autor, CampanaId, EmpresaId};
use plataforma::bd::{error_almacen, transaccion_de};
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

impl GuardarDisenos for EscrituraCampanasPg {
    /// En guardar se comprueba el archivo visto. En usar, la referencia inmutable del diseño elegido.
    async fn origen(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        diseno: Option<Uuid>,
        edicion: Option<Uuid>,
    ) -> Result<OrigenDiseno, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila = sqlx::query_as::<_, (String, String, Option<Uuid>, Option<String>)>(
            "WITH objetivo AS (
                SELECT d.archivo_id,d.origen,d.formato FROM campanas.landing_disenos d
                WHERE d.empresa_id=$1 AND d.campana_id=$2 AND d.id=$3
                UNION ALL SELECT $4::uuid,'generador','zip' WHERE $3 IS NULL
             )
             SELECT o.origen,o.formato,(a.datos->>'trabajo_id')::uuid,a.datos->>'huella_generacion'
             FROM objetivo o LEFT JOIN LATERAL (
               SELECT a.cambios->'despues' AS datos FROM campanas.auditoria a
               WHERE o.origen='generador' AND a.empresa_id=$1 AND a.entidad='campana'
                 AND a.entidad_id=$2 AND a.accion='generar_pagina'
                 AND a.cambios->'despues'->>'archivo_id'=o.archivo_id::text
               ORDER BY a.creado_en DESC, a.id DESC LIMIT 1
             ) a ON true",
        )
        .bind(empresa.valor())
        .bind(campana.valor())
        .bind(diseno)
        .bind(edicion)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        let (origen, formato, trabajo, huella) = fila.ok_or(ErrorGuardar::NoExiste("diseno"))?;
        match (origen.as_str(), formato.as_str(), trabajo, huella) {
            ("generador", "zip", Some(trabajo), Some(huella_generacion)) => Ok(OrigenDiseno::Generado {
                trabajo,
                huella_generacion,
            }),
            ("subida", "html", _, _) => Ok(OrigenDiseno::HtmlImportado),
            ("subida", "zip", _, _) => Ok(OrigenDiseno::ZipImportado),
            _ => Err(ErrorGuardar::Version),
        }
    }

    /// El candado serializa la captura con generación y recuperación. El reintento no duplica la auditoría.
    async fn cambiar_diseno(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        campana: CampanaId,
        cambio: CambioDiseno,
    ) -> Result<(), ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let (estado, version, _) = candado(&mut tx, empresa, campana).await?;
        if estado == EstadoCampana::Terminada || version != cambio.edicion.version {
            return Err(ErrorGuardar::Version);
        }
        let (e, c) = (empresa.valor(), campana.valor());
        let (archivo,origen,huella,ronda) = sqlx::query_as::<_,(Option<Uuid>,Option<String>,Option<String>,Option<time::OffsetDateTime>)>(
            "SELECT archivo_id,origen,revision_huella,revisada_en FROM campanas.landings WHERE empresa_id=$1 AND campana_id=$2 FOR UPDATE")
            .bind(e).bind(c).fetch_optional(&mut *tx).await.map_err(error_almacen)?.ok_or(ErrorGuardar::NoExiste("landing"))?;
        if archivo != cambio.edicion.archivo {
            return Err(ErrorGuardar::Version);
        }
        let (accion, detalle) = match &cambio.accion {
            AccionDiseno::Guardar(nombre) => {
                if origen.as_deref() != Some(cambio.tipo.datos().0)
                    || huella.is_none()
                    || huella != cambio.revision
                    || ronda.is_none()
                    || ronda != cambio.revisada_en
                {
                    return Err(ErrorGuardar::Version);
                }
                let id = guardar(&mut tx, e, c, &cambio, nombre).await?;
                (
                    "guardar_diseno",
                    id.map(|id| json!({"diseno_id":id,"archivo_id":archivo})),
                )
            }
            AccionDiseno::Usar(id) => {
                let nuevo = usar(&mut tx, e, c, *id, &cambio).await?;
                (
                    "usar_diseno",
                    Some(json!({"diseno_id":id,"archivo_id":nuevo,"version":version+1})),
                )
            }
        };
        if let Some(detalle) = detalle {
            anotar(&mut tx, autor, empresa, accion, c, Value::Null, detalle).await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }
}

/// La unicidad conserva el nombre y el autor de la primera captura del mismo archivo.
async fn guardar(
    tx: &mut PgConnection,
    e: Uuid,
    c: Uuid,
    cambio: &CambioDiseno,
    nombre: &str,
) -> Result<Option<Uuid>, ErrorGuardar> {
    let (origen, formato) = cambio.tipo.datos();
    Ok(sqlx::query_scalar(
        "INSERT INTO campanas.landing_disenos (empresa_id,campana_id,archivo_id,nombre,creado_por,huella,origen,formato)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT ON CONSTRAINT landing_disenos_version DO NOTHING RETURNING id")
        .bind(e).bind(c).bind(cambio.edicion.archivo.ok_or(ErrorGuardar::Version)?)
        .bind(nombre).bind(cambio.usuario.valor()).bind(&cambio.huella).bind(origen).bind(formato)
        .fetch_optional(tx).await.map_err(error_almacen)?)
}

/// El kit exige compatibilidad. La subida vuelve al paso de revisión de la agenda y el formulario.
/// El montaje aprobado y su archivo permanecen disponibles para los visitantes.
async fn usar(
    tx: &mut PgConnection,
    e: Uuid,
    c: Uuid,
    id: Uuid,
    cambio: &CambioDiseno,
) -> Result<Uuid, ErrorGuardar> {
    let (origen, formato) = cambio.tipo.datos();
    let (archivo, guardada) = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT archivo_id,huella FROM campanas.landing_disenos
         WHERE empresa_id=$1 AND campana_id=$2 AND id=$3 AND origen=$4 AND formato=$5",
    )
    .bind(e)
    .bind(c)
    .bind(id)
    .bind(origen)
    .bind(formato)
    .fetch_optional(&mut *tx)
    .await
    .map_err(error_almacen)?
    .ok_or(ErrorGuardar::NoExiste("diseno"))?;
    if cambio.tipo == TipoDiseno::Generado && guardada != cambio.huella {
        return Err(ErrorGuardar::Version);
    }
    sqlx::query("UPDATE campanas.landings SET archivo_id=$3, origen=$4, revision_estado=NULL,
        publicada_en=CASE WHEN $4='subida' THEN NULL ELSE publicada_en END,
        revision_huella=NULL,revisada_en=NULL,abrio_en=NULL,meta_visto_en=NULL,meta_visto_por=NULL,prueba_en=NULL
        WHERE empresa_id=$1 AND campana_id=$2")
        .bind(e).bind(c).bind(archivo).bind(origen).execute(&mut *tx).await.map_err(error_almacen)?;
    sqlx::query(SQL_SUBIR_VERSION)
        .bind(e)
        .bind(c)
        .execute(tx)
        .await
        .map_err(error_almacen)?;
    Ok(archivo)
}
