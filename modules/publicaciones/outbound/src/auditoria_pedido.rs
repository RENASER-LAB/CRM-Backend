//! La fila de auditoría de un pedido de publicación, con actor «equipo». Implementa [`AuditarPedido`] en su propia
//! transacción de la empresa, con la misma función que usa la escritura ([`crate::auditoria::anotar`]). Como la publicación
//! todavía no existe cuando se pide, la fila lleva el id del trabajo de la cola, que es el mismo en cada reintento.

use crate::auditoria::anotar;
use kernel::{EmpresaId, ErrorAlmacen};
use plataforma::bd::{error_almacen, transaccion_de};
use publicaciones_application::ports::outbound::{AuditarPedido, DatosAuditoria};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

/// La auditoría de pedidos en PostgreSQL.
#[derive(Clone)]
pub struct AuditoriaPedidoPg {
    pool: PgPool,
}

impl AuditoriaPedidoPg {
    /// Con el pool de `crm_app`.
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl AuditarPedido for AuditoriaPedidoPg {
    /// Abre una transacción de la empresa, anota el pedido (`cambios` lleva solo el id del trabajo) y la cierra.
    async fn pedido_registrado(
        &self,
        empresa: EmpresaId,
        trabajo: Uuid,
        datos: &DatosAuditoria,
    ) -> Result<(), ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let cambios = json!({ "antes": null, "despues": { "trabajo": trabajo, "estado": "pedido" } });
        anotar(&mut tx, empresa, datos, trabajo, cambios).await?;
        tx.commit().await.map_err(error_almacen)
    }
}
