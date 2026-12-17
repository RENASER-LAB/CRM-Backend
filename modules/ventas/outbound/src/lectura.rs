//! Lado de las consultas del adaptador de ventas: lee en PostgreSQL con seguridad por fila y devuelve cifras, sin cargar
//! entidades del dominio ni escribir. Implementa [`LeerCobros`] y [`LeerProductos`]. Los montos salen en céntimos.

use crate::filas::{corrupto, monto};
use kernel::{EmpresaId, ErrorAlmacen};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;
use ventas_api::{ItemPedidoId, PedidoId, ProductoId};
use ventas_application::ports::outbound::{CifrasDeCobro, LeerCobros, LeerProductos};
use ventas_domain::Moneda;

/// Lectura de ventas en PostgreSQL.
#[derive(Clone)]
pub struct LecturaVentasPg {
    pool: PgPool,
}

impl LecturaVentasPg {
    /// Arma el adaptador de lectura sobre el pool de `crm_app`; lo crea `apps/api`.
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Las cifras de un ítem tal como las suma la base.
#[derive(FromRow)]
struct FilaCifras {
    item: Uuid,
    pedido: Uuid,
    moneda: String,
    total: i64,
    pagado: i64,
    enlace_enviado: bool,
}

impl LeerCobros for LecturaVentasPg {
    /// Las cifras del pedido de cada ítem en UNA sola consulta (sin N+1): el total de sus ítems, lo pagado (pagos aprobados menos
    /// reembolsos aprobados) y si algún enlace ya se envió. Los ítems de otra empresa no aparecen (seguridad por fila).
    async fn cifras_de_items(
        &self,
        empresa: EmpresaId,
        items: &[ItemPedidoId],
    ) -> Result<Vec<CifrasDeCobro>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let ids: Vec<Uuid> = items.iter().map(|i| i.valor()).collect();
        let filas: Vec<FilaCifras> = sqlx::query_as(
            "SELECT i.id AS item, i.pedido_id AS pedido, p.moneda::text AS moneda,
                    (SELECT COALESCE(SUM((x.precio_unitario * x.cantidad - x.descuento) * 100), 0)::bigint
                       FROM ventas.pedido_items x WHERE x.empresa_id = i.empresa_id AND x.pedido_id = i.pedido_id) AS total,
                    (SELECT COALESCE(SUM(g.monto) FILTER (WHERE g.estado = 'aprobado'), 0) * 100
                       FROM ventas.pagos g WHERE g.empresa_id = i.empresa_id AND g.pedido_id = i.pedido_id)::bigint
                    - (SELECT COALESCE(SUM(r.monto), 0) * 100
                         FROM ventas.reembolsos r JOIN ventas.pagos g ON g.empresa_id = r.empresa_id AND g.id = r.pago_id
                        WHERE r.empresa_id = i.empresa_id AND g.pedido_id = i.pedido_id AND r.aprobado_por IS NOT NULL)::bigint
                      AS pagado,
                    EXISTS (SELECT 1 FROM ventas.enlaces_pago e
                             WHERE e.empresa_id = i.empresa_id AND e.pedido_id = i.pedido_id AND e.enviado_en IS NOT NULL)
                      AS enlace_enviado
             FROM ventas.pedido_items i JOIN ventas.pedidos p ON p.empresa_id = i.empresa_id AND p.id = i.pedido_id
             WHERE i.empresa_id = $1 AND i.id = ANY($2) ORDER BY i.id",
        )
        .bind(empresa.valor())
        .bind(&ids)
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        filas
            .into_iter()
            .map(|f| {
                let moneda = Moneda::desde_texto(&f.moneda).map_err(corrupto)?;
                Ok(CifrasDeCobro {
                    item: ItemPedidoId::desde(f.item),
                    pedido: PedidoId::desde(f.pedido),
                    total: monto(f.total, moneda)?,
                    pagado: monto(f.pagado, moneda)?,
                    enlace_enviado: f.enlace_enviado,
                })
            })
            .collect()
    }
}

impl LeerProductos for LecturaVentasPg {
    /// ¿Existe el producto en la empresa? Con la seguridad por fila, uno de otra empresa responde `false`.
    async fn existe(&self, empresa: EmpresaId, producto: ProductoId) -> Result<bool, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM ventas.productos WHERE empresa_id = $1 AND id = $2)")
            .bind(empresa.valor())
            .bind(producto.valor())
            .fetch_one(&mut *tx)
            .await
            .map_err(error_almacen)
    }
}
