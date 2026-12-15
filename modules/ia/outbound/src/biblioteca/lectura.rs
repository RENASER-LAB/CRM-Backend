//! Busca en la biblioteca con el texto completo de PostgreSQL y devuelve vistas, sin entidades del dominio (CQRS,
//! `arquitectura.md` §8). Implementa `LeerBiblioteca`; lo usa `ServicioBiblioteca`.
//!
//! Documentación oficial de PostgreSQL 18, capítulo 12 («Full Text Search»): la consulta se arma con `websearch_to_tsquery`
//! (§12.3.2, «Parsing Queries»: acepta texto libre sin errores de sintaxis, une las palabras con `&`, y entiende comillas,
//! `or` y `-`) y se ordena con `ts_rank` (§12.3.3, «Ranking Search Results»: puntúa por la frecuencia de los lexemas que
//! coinciden). El índice GIN de `busqueda` se explica en §12.9.

use ia_api::FragmentoEncontrado;
use ia_application::LeerBiblioteca;
use ia_domain::{Consulta, LimiteBusqueda};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

/// Los fragmentos listos y sin usar que responden a la consulta. Con marca pedida ($2): salen los de esa marca (nivel 0) y los
/// comunes, sin marca (nivel 1); los de otras marcas no. Sin marca pedida entran todos, en el mismo nivel. Dentro de cada
/// nivel manda `ts_rank`; el desempate por documento y orden hace estable la respuesta.
const SQL_BUSCAR: &str = "WITH q AS (SELECT websearch_to_tsquery('spanish', $3) AS consulta)
    SELECT d.id AS documento, f.orden, d.titulo, f.texto
    FROM ia.documento_fragmentos f
    JOIN ia.documentos d ON d.empresa_id = f.empresa_id AND d.id = f.documento_id
    CROSS JOIN q
    WHERE f.empresa_id = $1
      AND d.estado = 'listo'
      AND f.usado_en IS NULL
      AND f.busqueda @@ q.consulta
      AND ($2::uuid IS NULL OR d.marca_id IS NULL OR d.marca_id = $2)
    ORDER BY CASE WHEN $2::uuid IS NOT NULL AND d.marca_id = $2 THEN 0 ELSE 1 END,
             ts_rank(f.busqueda, q.consulta) DESC, d.id, f.orden
    LIMIT $4";

/// Una fila de [`SQL_BUSCAR`].
#[derive(FromRow)]
struct FilaFragmento {
    documento: Uuid,
    orden: i32,
    titulo: String,
    texto: String,
}

/// La búsqueda de la biblioteca en PostgreSQL.
#[derive(Clone)]
pub struct LecturaBibliotecaPg {
    pool: PgPool,
}

impl LecturaBibliotecaPg {
    /// Arma el adaptador con el pool de `crm_app`.
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl LeerBiblioteca for LecturaBibliotecaPg {
    /// Una transacción corta de la empresa (la seguridad por fila ya la limita) con [`SQL_BUSCAR`]; la consulta va siempre
    /// como parámetro.
    async fn buscar(
        &self,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
        consulta: &Consulta,
        limite: LimiteBusqueda,
    ) -> Result<Vec<FragmentoEncontrado>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaFragmento> = sqlx::query_as(SQL_BUSCAR)
            .bind(empresa.valor())
            .bind(marca.map(MarcaId::valor))
            .bind(consulta.como_texto())
            .bind(i64::from(limite.valor()))
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(filas
            .into_iter()
            .map(|f| FragmentoEncontrado {
                documento: f.documento,
                orden: f.orden,
                titulo: f.titulo,
                texto: f.texto,
            })
            .collect())
    }
}
