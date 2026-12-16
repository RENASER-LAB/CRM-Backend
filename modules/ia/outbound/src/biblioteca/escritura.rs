//! Anota que una marca ya usó una fuente de la biblioteca. Implementa `GuardarUsoFuente`; lo usa `ServicioBiblioteca` y lo
//! lee la búsqueda de `lectura.rs` para no devolverle esa fuente a esa marca.

use ia_application::GuardarUsoFuente;
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::PgPool;
use uuid::Uuid;

/// Guarda el uso solo si el documento existe en la empresa (si no, no inserta nada) y no lo tenía ya la marca: repetirlo
/// conserva la primera hora.
const SQL_MARCAR: &str = "INSERT INTO ia.documento_usos (empresa_id, marca_id, documento_id)
    SELECT d.empresa_id, $2, d.id FROM ia.documentos d WHERE d.empresa_id = $1 AND d.id = $3
    ON CONFLICT (empresa_id, marca_id, documento_id) DO NOTHING";

/// El registro de fuentes usadas de la biblioteca en PostgreSQL.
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

impl GuardarUsoFuente for EscrituraBibliotecaPg {
    /// Una transacción corta de la empresa con [`SQL_MARCAR`]. Si el documento no existe, es de otra empresa (la política
    /// por fila no lo deja ver) o la marca ya lo había usado, no toca nada y no es error. Una marca que no es de la empresa
    /// sí falla (la clave foránea compuesta): es un error de quien llama.
    async fn marcar_usada(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        documento: Uuid,
    ) -> Result<(), ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        sqlx::query(SQL_MARCAR)
            .bind(empresa.valor())
            .bind(marca.valor())
            .bind(documento)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)
    }
}
