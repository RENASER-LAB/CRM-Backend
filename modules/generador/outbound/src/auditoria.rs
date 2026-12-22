//! La lectura de `generador.auditoria`, la única tabla de este módulo, para `GET …/auditoria` (issue #132).

use kernel::{ConsultaAuditoria, CursorAuditoria, EmpresaId, ErrorAlmacen, Limite, RegistroAuditoria};
use sqlx::PgPool;

/// Lo que se pidió, canceló o aprobó en el generador de landings.
#[derive(Clone)]
pub struct LecturaAuditoriaGeneradorPg {
    pool: PgPool,
}

impl LecturaAuditoriaGeneradorPg {
    /// Usa el pool de `crm_app` que arma `apps/api`.
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl ConsultaAuditoria for LecturaAuditoriaGeneradorPg {
    /// La auditoría de este módulo en la empresa, con [`plataforma::auditoria::leer`].
    async fn auditoria(
        &self,
        empresa: EmpresaId,
        despues: Option<CursorAuditoria>,
        limite: Limite,
    ) -> Result<Vec<RegistroAuditoria>, ErrorAlmacen> {
        plataforma::auditoria::leer(
            &self.pool,
            plataforma::sql_leer_auditoria!("generador"),
            empresa,
            despues,
            limite,
        )
        .await
    }
}
