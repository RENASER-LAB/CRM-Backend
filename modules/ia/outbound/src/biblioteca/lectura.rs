//! Busca en la biblioteca con el texto completo de PostgreSQL y devuelve vistas, sin entidades del dominio (CQRS,
//! `arquitectura.md` §8). Implementa `LeerBiblioteca`; lo usa `ServicioBiblioteca`.
//!
//! Documentación oficial de PostgreSQL 18, capítulo 12 («Full Text Search»), igual que la búsqueda de n8n (migración 031):
//! el texto de la consulta pasa por `to_tsvector('spanish', …)` (§12.3.1) y sus lexemas, ya reducidos a su raíz, se unen con
//! `|` en un `tsquery` escrito a mano (§8.11.2: un `tsquery` así no se normaliza otra vez, por eso los lexemas salen ya
//! normalizados y entre comillas con `quote_literal`). Coincide con CUALQUIERA de las palabras y la relevancia decide. Se
//! ordena con `ts_rank_cd` (§12.3.3, «Ranking Search Results»: puntúa por la cercanía de los lexemas que coinciden;
//! `ts_rank` solo cuenta su frecuencia). `tsvector_to_array` está en §9.13 y el índice GIN de `busqueda` en §12.9.

use ia_api::FragmentoEncontrado;
use ia_application::LeerBiblioteca;
use ia_domain::{Consulta, LimiteBusqueda, MAX_FRAGMENTOS_POR_FUENTE};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId, RolId};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

/// Los fragmentos de documentos listos que responden a alguna palabra de la consulta ($3), sin las fuentes que la marca
/// pedida ($2) ya usó. Con marca: salen los de esa marca (nivel 0) y los comunes, sin marca (nivel 1); los de otras marcas no.
/// Sin marca entran todos, en el mismo nivel y sin excluir usos. De cada documento quedan los $5 mejores fragmentos (`posicion`,
/// como el `rn` de WF-05) y de ahí los $4 primeros: primero el nivel y luego `ts_rank_cd`; el desempate por documento y orden
/// hace estable la respuesta. Solo entran los documentos que se entregan al rol $6 (spec 025, 025-R9): sin filas, nadie.
const SQL_BUSCAR: &str = concat!(
    "WITH q AS (
        SELECT coalesce(string_agg(quote_literal(t), ' | '), '')::tsquery AS consulta
        FROM unnest(tsvector_to_array(to_tsvector('spanish', $3))) AS t
    ), candidatos AS (
        SELECT d.id AS documento, f.orden, d.titulo, f.texto,
               CASE WHEN $2::uuid IS NOT NULL AND d.marca_id = $2 THEN 0 ELSE 1 END AS nivel,
               ts_rank_cd(f.busqueda, q.consulta) AS relevancia
        FROM ia.documento_fragmentos f
        JOIN ia.documentos d ON d.empresa_id = f.empresa_id AND d.id = f.documento_id
        CROSS JOIN q
        WHERE f.empresa_id = $1
          AND d.estado = 'listo'
          AND f.busqueda @@ q.consulta
          AND ($2::uuid IS NULL OR d.marca_id IS NULL OR d.marca_id = $2)
          AND ",
    solo_para_el_rol!("$6"),
    "
          AND NOT EXISTS (SELECT 1 FROM ia.documento_usos u
                          WHERE u.empresa_id = d.empresa_id AND u.documento_id = d.id AND u.marca_id = $2)
    ), por_fuente AS (
        SELECT *, row_number() OVER (PARTITION BY documento ORDER BY relevancia DESC, orden) AS posicion
        FROM candidatos
    )
    SELECT documento, orden, titulo, texto
    FROM por_fuente
    WHERE posicion <= $5
    ORDER BY nivel, relevancia DESC, documento, orden
    LIMIT $4"
);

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
        rol: RolId,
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
            .bind(i64::from(MAX_FRAGMENTOS_POR_FUENTE))
            .bind(rol.valor())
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
