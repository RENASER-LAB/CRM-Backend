//! Las consultas de documentos en PostgreSQL, con vistas armadas por SQL directo y sin entidades (CQRS, `arquitectura.md`
//! §8): listar, ver y la búsqueda por similitud con pgvector (spec 025, 025-R6 y 025-R7). Implementa `LeerDocumentos` y
//! `BuscarSimilares`.
//!
//! La búsqueda filtra por empresa (la seguridad por fila y `f.empresa_id`), estado `listo`, modelo vigente, marca y rol **en
//! la misma sentencia** que ordena por distancia coseno (`<=>`): lo que no pasa el filtro no sale de PostgreSQL. Con el
//! índice HNSW el filtro se aplica después de recorrer el índice y podría devolver menos de `k`; por eso la transacción fija
//! `hnsw.iterative_scan = strict_order` (pgvector 0.8, «Iterative Index Scans»: sigue recorriendo hasta juntar `k` en orden
//! exacto, con el tope `hnsw.max_scan_tuples`). https://github.com/pgvector/pgvector#iterative-index-scans

use super::DocumentosPg;
use ia_api::FragmentoSimilar;
use ia_application::{BuscarSimilares, DocumentoVista, FiltroSimilitud, LeerDocumentos};
use ia_domain::{DocumentoId, Embedding, EstadoDocumento, MotivoFalloDocumento};
use kernel::{EmpresaId, ErrorAlmacen, Limite, MarcaId, RolId};
use pgvector::Vector;
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::FromRow;
use time::OffsetDateTime;
use uuid::Uuid;

/// Las columnas de la vista de un documento, sin su texto: cuántos fragmentos tiene, cuántos con vector y sus roles.
macro_rules! vista_sql {
    ($donde:literal) => {
        concat!(
            "SELECT d.id, d.titulo, d.origen, d.tema, d.marca_id, d.estado, d.motivo_fallo, d.intentos, d.creado_en,
                (SELECT count(*) FROM ia.documento_fragmentos f
                 WHERE f.empresa_id = d.empresa_id AND f.documento_id = d.id) AS fragmentos,
                (SELECT count(*) FROM ia.documento_fragmentos f
                 WHERE f.empresa_id = d.empresa_id AND f.documento_id = d.id AND f.embedding IS NOT NULL) AS con_vector,
                ARRAY(SELECT r.rol_id FROM ia.documento_roles r
                      WHERE r.empresa_id = d.empresa_id AND r.documento_id = d.id ORDER BY r.rol_id) AS roles
             FROM ia.documentos d WHERE d.empresa_id = $1 ",
            $donde
        )
    };
}

const SQL_LISTAR: &str = vista_sql!("AND ($2::uuid IS NULL OR d.id > $2) ORDER BY d.id LIMIT $3");
const SQL_VER: &str = vista_sql!("AND d.id = $2");

/// Pide a pgvector que siga recorriendo el índice hasta juntar `k` resultados en orden exacto, solo en esta transacción.
const SQL_BARRIDO_ITERATIVO: &str = "SELECT set_config('hnsw.iterative_scan', 'strict_order', true)";

/// Los fragmentos más cercanos a `$2` de documentos `listo` de la empresa, del modelo `$3`, comunes o de la marca `$4` y que
/// se entregan al rol `$5` (sin filas, nadie). Hasta `$6`.
const SQL_SIMILARES: &str = concat!(
    "SELECT f.documento_id AS documento, f.orden, d.titulo, f.texto, (f.embedding <=> $2) AS distancia
     FROM ia.documento_fragmentos f
     JOIN ia.documentos d ON d.empresa_id = f.empresa_id AND d.id = f.documento_id
     WHERE f.empresa_id = $1
       AND d.estado = 'listo'
       AND f.modelo = $3 AND f.embedding IS NOT NULL
       AND (d.marca_id IS NULL OR d.marca_id = $4)
       AND ",
    solo_para_el_rol!("$5"),
    "
     ORDER BY f.embedding <=> $2
     LIMIT $6"
);

/// Una fila de [`vista_sql!`].
#[derive(FromRow)]
struct FilaDocumento {
    id: Uuid,
    titulo: String,
    origen: String,
    tema: Option<String>,
    marca_id: Option<Uuid>,
    estado: String,
    motivo_fallo: Option<String>,
    intentos: i16,
    creado_en: OffsetDateTime,
    fragmentos: i64,
    con_vector: i64,
    roles: Vec<Uuid>,
}

impl FilaDocumento {
    /// La vista; un estado o un motivo que no conoce el dominio es un error interno (la base y el código se separaron).
    fn a_vista(self) -> Result<DocumentoVista, ErrorAlmacen> {
        let estado = EstadoDocumento::desde_texto(&self.estado).ok_or_else(|| {
            ErrorAlmacen::Interno(format!("estado de documento desconocido: {}", self.estado))
        })?;
        let motivo_fallo = match self.motivo_fallo.as_deref() {
            None => None,
            Some(m) => Some(
                MotivoFalloDocumento::desde_texto(m)
                    .ok_or_else(|| ErrorAlmacen::Interno(format!("motivo de fallo desconocido: {m}")))?,
            ),
        };
        Ok(DocumentoVista {
            id: DocumentoId::desde(self.id),
            titulo: self.titulo,
            origen: self.origen,
            tema: self.tema,
            marca: self.marca_id.map(MarcaId::desde),
            estado,
            motivo_fallo,
            intentos: self.intentos,
            fragmentos: self.fragmentos,
            con_vector: self.con_vector,
            roles: self.roles.into_iter().map(RolId::desde).collect(),
            creado_en: self.creado_en,
        })
    }
}

/// Una fila de [`SQL_SIMILARES`].
#[derive(FromRow)]
struct FilaSimilar {
    documento: Uuid,
    orden: i32,
    titulo: String,
    texto: String,
    distancia: f64,
}

impl LeerDocumentos for DocumentosPg {
    /// [`SQL_LISTAR`] en una transacción corta de la empresa: hasta `limite + 1`, para saber si hay otra página.
    async fn listar(
        &self,
        empresa: EmpresaId,
        despues: Option<DocumentoId>,
        limite: Limite,
    ) -> Result<Vec<DocumentoVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaDocumento> = sqlx::query_as(SQL_LISTAR)
            .bind(empresa.valor())
            .bind(despues.map(DocumentoId::valor))
            .bind(i64::from(limite.valor()) + 1)
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        filas.into_iter().map(FilaDocumento::a_vista).collect()
    }

    /// [`SQL_VER`] en una transacción corta de la empresa.
    async fn ver(
        &self,
        empresa: EmpresaId,
        documento: DocumentoId,
    ) -> Result<Option<DocumentoVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaDocumento> = sqlx::query_as(SQL_VER)
            .bind(empresa.valor())
            .bind(documento.valor())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        fila.map(FilaDocumento::a_vista).transpose()
    }
}

impl BuscarSimilares for DocumentosPg {
    /// En una transacción de la empresa: [`SQL_BARRIDO_ITERATIVO`] y [`SQL_SIMILARES`], con la pregunta como
    /// `pgvector::Vector` y todo lo demás como parámetro.
    async fn buscar(
        &self,
        empresa: EmpresaId,
        filtro: &FiltroSimilitud,
        pregunta: &Embedding,
    ) -> Result<Vec<FragmentoSimilar>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        sqlx::query(SQL_BARRIDO_ITERATIVO)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let filas: Vec<FilaSimilar> = sqlx::query_as(SQL_SIMILARES)
            .bind(empresa.valor())
            .bind(Vector::from(pregunta.valores().to_vec()))
            .bind(&filtro.modelo)
            .bind(filtro.marca.map(MarcaId::valor))
            .bind(filtro.rol.valor())
            .bind(i64::from(filtro.k))
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(filas
            .into_iter()
            .map(|f| FragmentoSimilar {
                documento: f.documento,
                orden: f.orden,
                titulo: f.titulo,
                texto: f.texto,
                distancia: f.distancia,
            })
            .collect())
    }
}
