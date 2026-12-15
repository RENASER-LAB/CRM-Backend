//! Marca un fragmento de la biblioteca como ya usado. Implementa `GuardarUsoFragmento`; lo usa `ServicioBiblioteca` y
//! lo lee la búsqueda de `lectura.rs` para no devolver ese fragmento.

use ia_application::GuardarUsoFragmento;
use kernel::{EmpresaId, ErrorAlmacen};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::PgPool;
use uuid::Uuid;

/// Pone la hora de uso solo a un fragmento que no la tenía: repetirlo conserva la primera hora.
const SQL_MARCAR: &str = "UPDATE ia.documento_fragmentos SET usado_en = now()
    WHERE empresa_id = $1 AND documento_id = $2 AND orden = $3 AND usado_en IS NULL";

/// La marca de uso de la biblioteca en PostgreSQL.
#[derive(Clone)]
pub struct EscrituraBibliotecaPg {
    pool: PgPool,
}

impl EscrituraBibliotecaPg {
    /// Arma el adaptador con el pool de `crm_app`.
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl GuardarUsoFragmento for EscrituraBibliotecaPg {
    /// Una transacción corta de la empresa con [`SQL_MARCAR`]. Si el fragmento no existe, es de otra empresa (la política
    /// por fila no lo deja ver) o ya estaba marcado, no toca nada y no es error.
    async fn marcar_usado(
        &self,
        empresa: EmpresaId,
        documento: Uuid,
        orden: i32,
    ) -> Result<(), ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        sqlx::query(SQL_MARCAR)
            .bind(empresa.valor())
            .bind(documento)
            .bind(orden)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)
    }
}
