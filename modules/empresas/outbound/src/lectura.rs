//! Lado de las consultas del adaptador de empresas: SQL directo que arma las vistas, sin pasar por la entidad del
//! dominio. Implementa [`LeerEmpresas`]; no escribe nada (lo vigila `architecture-tests`). Lo que cambia datos está en
//! `escritura.rs`.

use crate::auditoria::SQL_LEER;
use crate::filas::{Fila, leer_fila};
use empresas_application::EmpresaVista;
use empresas_application::ports::outbound::LeerEmpresas;
use empresas_domain::EstadoEmpresa;
use kernel::{ConsultaAuditoria, CursorAuditoria, EmpresaId, ErrorAlmacen, Limite, RegistroAuditoria};
use plataforma::bd::error_almacen;
use sqlx::PgPool;

/// Lectura de empresas en PostgreSQL.
#[derive(Clone)]
pub struct LecturaEmpresasPg {
    pool: PgPool,
}

impl LecturaEmpresasPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl LeerEmpresas for LecturaEmpresasPg {
    /// Una sola sentencia, la misma que carga la entidad ([`leer_fila`]), copiada a la vista.
    async fn ver(&self, id: EmpresaId) -> Result<Option<EmpresaVista>, ErrorAlmacen> {
        leer_fila(&self.pool, id).await?.map(Fila::a_vista).transpose()
    }

    /// Página por cursor (id mayor que `despues`), que no se desordena si se crean empresas mientras se recorre.
    async fn listar(
        &self,
        estado: Option<EstadoEmpresa>,
        despues: Option<EmpresaId>,
        limite: Limite,
    ) -> Result<Vec<EmpresaVista>, ErrorAlmacen> {
        let sql = concat!(
            "SELECT ",
            columnas!(),
            " FROM empresas.empresas
             WHERE ($1::text IS NULL OR estado = $1) AND ($2::uuid IS NULL OR id > $2)
             ORDER BY id LIMIT $3"
        );
        let filas: Vec<Fila> = sqlx::query_as(sql)
            .bind(estado.map(EstadoEmpresa::como_texto))
            .bind(despues.map(EmpresaId::valor))
            .bind(i64::from(limite.valor()) + 1)
            .fetch_all(&self.pool)
            .await
            .map_err(error_almacen)?;
        filas.into_iter().map(Fila::a_vista).collect()
    }
}

impl ConsultaAuditoria for LecturaEmpresasPg {
    /// La auditoría de la empresa en `empresas.auditoria`, con [`plataforma::auditoria::leer`]: una página por cursor
    /// `(creado_en, id)` dentro de una transacción fijada a la empresa. Solo lee.
    async fn auditoria(
        &self,
        empresa: EmpresaId,
        despues: Option<CursorAuditoria>,
        limite: Limite,
    ) -> Result<Vec<RegistroAuditoria>, ErrorAlmacen> {
        plataforma::auditoria::leer(&self.pool, SQL_LEER, empresa, despues, limite).await
    }
}
