//! La cola del trabajador de vectores en PostgreSQL (spec 025, 025-R3). Tomar ve los documentos de todas las empresas en una
//! transacción del trabajador (`app.trabajador = 'ia'`, políticas `del_trabajador_*` de la migración 0006) y los arrienda con
//! `FOR UPDATE SKIP LOCKED`; guardar vectores y anotar un fallo van por la transacción de la empresa del documento. Cada
//! operación es corta: mientras se espera al proveedor no hay ninguna abierta (ARCH-06). Implementa `ColaDeEmbeddings`; la
//! usa `ServicioEmbeddings`.

use super::DocumentosPg;
use ia_application::{ArriendoVectores, ColaDeEmbeddings, LotePendiente};
use ia_domain::{DocumentoId, Embedding, MotivoFalloDocumento};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use pgvector::Vector;
use plataforma::bd::{error_almacen, transaccion, transaccion_de};
use sqlx::FromRow;
use time::OffsetDateTime;
use uuid::Uuid;

/// Fija `app.trabajador`, que es lo que leen las políticas `del_trabajador_*`.
const SQL_TRABAJADOR: &str = "SELECT set_config('app.trabajador', 'ia', true)";

/// Toma el siguiente documento `procesando` cuya hora llegó (o sin hora) que ningún otro trabajador tenga bloqueado, y lo
/// arrienda hasta `$2` en la misma sentencia. La versión de la fila (`xmin`) distingue incluso dos tomas con igual
/// vencimiento tras reactivar. Se usa solo durante el arriendo y junto con su vencimiento, nunca como id permanente.
/// https://www.postgresql.org/docs/18/ddl-system-columns.html
const SQL_TOMAR: &str = "WITH siguiente AS (
        SELECT empresa_id, id FROM ia.documentos
        WHERE estado = 'procesando' AND (siguiente_intento_en IS NULL OR siguiente_intento_en <= $1)
        ORDER BY siguiente_intento_en NULLS FIRST, creado_en, id
        LIMIT 1
        FOR UPDATE SKIP LOCKED)
    UPDATE ia.documentos d SET siguiente_intento_en = $2
    FROM siguiente s WHERE d.empresa_id = s.empresa_id AND d.id = s.id
    RETURNING d.id, d.empresa_id, d.marca_id, d.intentos,
              d.xmin::text::bigint AS version, d.siguiente_intento_en AS vence";
const SQL_PENDIENTES: &str = "SELECT orden, texto FROM ia.documento_fragmentos
    WHERE empresa_id = $1 AND documento_id = $2 AND embedding IS NULL ORDER BY orden LIMIT $3";
/// Escribe los vectores solo donde todavía no hay: repetir un lote no cambia nada (idempotente).
const SQL_GUARDAR: &str = "UPDATE ia.documento_fragmentos f SET modelo = $3, embedding = v.embedding
    FROM unnest($4::integer[], $5::vector[]) AS v(orden, embedding)
    WHERE f.empresa_id = $1 AND f.documento_id = $2 AND f.orden = v.orden AND f.embedding IS NULL";
/// Sin fragmentos pendientes, un documento `procesando` pasa a `listo`.
const SQL_LISTO: &str = "UPDATE ia.documentos d
    SET estado = 'listo', intentos = 0, motivo_fallo = NULL, siguiente_intento_en = NULL
    WHERE d.empresa_id = $1 AND d.id = $2 AND d.estado = 'procesando'
      AND NOT EXISTS (SELECT 1 FROM ia.documento_fragmentos f
                      WHERE f.empresa_id = d.empresa_id AND f.documento_id = d.id AND f.embedding IS NULL)";
/// Bloquea la fila de la toma `$3` con vencimiento `$4`. La vigencia se mira después, con la hora del reloj y la fila ya
/// bloqueada: `now()` es la hora en que empezó la transacción, y quien esperó el bloqueo podría escribir vencido (issue #90).
/// https://www.postgresql.org/docs/18/functions-datetime.html#FUNCTIONS-DATETIME-CURRENT
macro_rules! con_la_toma {
    ($resto:literal) => {
        concat!(
            "WITH toma AS MATERIALIZED (
                SELECT id, siguiente_intento_en AS vence FROM ia.documentos
                WHERE empresa_id = $1 AND id = $2 AND estado = 'procesando'
                  AND xmin::text::bigint = $3 AND siguiente_intento_en = $4
                FOR UPDATE) ",
            $resto,
            " FROM toma t WHERE d.empresa_id = $1 AND d.id = t.id AND t.vence > clock_timestamp()"
        )
    };
}
/// Comprueba y consume el arriendo antes de escribir los vectores. La fila queda bloqueada hasta el commit, así otra toma
/// no puede adelantarse mientras se guarda el lote. Si algo falla, el rollback conserva el arriendo.
const SQL_CONSUMIR: &str = con_la_toma!("UPDATE ia.documentos d SET siguiente_intento_en = NULL");
/// Un intento fallido: suma el intento, guarda el motivo y la hora del siguiente; al llegar a `$7`, `fallido`.
const SQL_FALLO: &str = con_la_toma!(
    "UPDATE ia.documentos d
    SET intentos = d.intentos + 1, motivo_fallo = $5, siguiente_intento_en = $6,
        estado = CASE WHEN d.intentos + 1 >= $7 THEN 'fallido' ELSE d.estado END"
);

/// El documento recién tomado.
#[derive(FromRow)]
struct FilaTomada {
    version: i64,
    vence: OffsetDateTime,
    id: Uuid,
    empresa_id: Uuid,
    marca_id: Option<Uuid>,
    intentos: i16,
}

impl ColaDeEmbeddings for DocumentosPg {
    /// En una transacción del trabajador: [`SQL_TOMAR`] y, del documento tomado, [`SQL_PENDIENTES`].
    async fn tomar(
        &self,
        ahora: OffsetDateTime,
        arrendar_hasta: OffsetDateTime,
        max_fragmentos: u16,
    ) -> Result<Option<LotePendiente>, ErrorAlmacen> {
        let mut tx = transaccion(&self.pool).await?;
        sqlx::query(SQL_TRABAJADOR)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let Some(fila): Option<FilaTomada> = sqlx::query_as(SQL_TOMAR)
            .bind(ahora)
            .bind(arrendar_hasta)
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?
        else {
            tx.commit().await.map_err(error_almacen)?;
            return Ok(None);
        };
        let fragmentos: Vec<(i32, String)> = sqlx::query_as(SQL_PENDIENTES)
            .bind(fila.empresa_id)
            .bind(fila.id)
            .bind(i64::from(max_fragmentos))
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(Some(LotePendiente {
            arriendo: ArriendoVectores {
                version: fila.version,
                vence: fila.vence,
            },
            empresa: EmpresaId::desde(fila.empresa_id),
            documento: DocumentoId::desde(fila.id),
            marca: fila.marca_id.map(MarcaId::desde),
            intentos: fila.intentos,
            fragmentos,
        }))
    }

    /// En una transacción de la empresa, [`SQL_CONSUMIR`] descarta respuestas atrasadas antes de [`SQL_GUARDAR`] y
    /// [`SQL_LISTO`]. Si faltan vectores el documento queda disponible para el siguiente lote.
    async fn guardar_vectores(
        &self,
        empresa: EmpresaId,
        documento: DocumentoId,
        arriendo: ArriendoVectores,
        modelo: &str,
        vectores: &[(i32, Embedding)],
    ) -> Result<Option<bool>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let tomado = sqlx::query(SQL_CONSUMIR)
            .bind(empresa.valor())
            .bind(documento.valor())
            .bind(arriendo.version)
            .bind(arriendo.vence)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        if tomado.rows_affected() == 0 {
            tx.commit().await.map_err(error_almacen)?;
            return Ok(None);
        }
        if !vectores.is_empty() {
            let ordenes: Vec<i32> = vectores.iter().map(|(o, _)| *o).collect();
            let valores: Vec<Vector> = vectores
                .iter()
                .map(|(_, v)| Vector::from(v.valores().to_vec()))
                .collect();
            sqlx::query(SQL_GUARDAR)
                .bind(empresa.valor())
                .bind(documento.valor())
                .bind(modelo)
                .bind(ordenes)
                .bind(valores)
                .execute(&mut *tx)
                .await
                .map_err(error_almacen)?;
        }
        let listo = sqlx::query(SQL_LISTO)
            .bind(empresa.valor())
            .bind(documento.valor())
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?
            .rows_affected()
            > 0;
        tx.commit().await.map_err(error_almacen)?;
        Ok(Some(listo))
    }

    /// [`SQL_FALLO`] solo aumenta el contador del lote si la misma toma sigue vigente.
    async fn registrar_fallo(
        &self,
        empresa: EmpresaId,
        documento: DocumentoId,
        arriendo: ArriendoVectores,
        motivo: MotivoFalloDocumento,
        siguiente_intento: OffsetDateTime,
        max_intentos: i16,
    ) -> Result<bool, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let cambio = sqlx::query(SQL_FALLO)
            .bind(empresa.valor())
            .bind(documento.valor())
            .bind(arriendo.version)
            .bind(arriendo.vence)
            .bind(motivo.como_texto())
            .bind(siguiente_intento)
            .bind(max_intentos)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(cambio.rows_affected() == 1)
    }
}
