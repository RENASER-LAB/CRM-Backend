//! Los documentos de la biblioteca en PostgreSQL con pgvector (spec 025, migración 0006): subir, roles y estado
//! (`escritura`), la cola del trabajador de vectores (`cola`) y las consultas, con la búsqueda por similitud (`lectura`),
//! cada lado en su archivo (CQRS ligero). Una sola estructura, [`DocumentosPg`], los implementa todos sobre el pool de
//! `crm_app`.

mod cola;
mod escritura;
mod lectura;

use sqlx::PgPool;

/// Los documentos en PostgreSQL. `apps/api` lo pasa a los servicios de comandos, consultas, trabajador y búsqueda.
#[derive(Clone)]
pub struct DocumentosPg {
    pool: PgPool,
}

impl DocumentosPg {
    /// Arma el adaptador con el pool de `crm_app` (que no es superusuario: la seguridad por fila vale).
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}
