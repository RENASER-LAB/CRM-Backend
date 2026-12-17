//! Los pedidos en PostgreSQL: crear uno con sus ítems en una sola transacción y buscar a qué pedido pertenece un pago.

use crate::auditoria;
use crate::enganche::AlCambiarPedido;
use crate::escritura::{EscrituraVentasPg, error_al_guardar};
use kernel::MarcaId;
use kernel::{Autor, EmpresaId, ErrorAlmacen};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::PgConnection;
use uuid::Uuid;
use ventas_api::{ItemPedidoId, PagoId, PedidoId};
use ventas_application::ports::outbound::{
    CrearPedido, ErrorGuardar, Objetivo, PedidoGuardado, PedidoPorGuardar, ResolverPedido,
};

/// Inserta el pedido, sus ítems y su auditoría con la conexión de una transacción ya abierta y fijada a la empresa; no la
/// confirma. La usan [`CrearPedido::crear_pedido`] (que abre la suya) y `en_transaccion` (que usa la de eventos). Un contacto u
/// oportunidad que no es de la empresa (o una oportunidad de otro contacto) es una referencia inválida.
pub(crate) async fn insertar_pedido(
    c: &mut PgConnection,
    autor: &Autor,
    empresa: EmpresaId,
    nuevo: PedidoPorGuardar<'_>,
) -> Result<PedidoGuardado, ErrorGuardar> {
    let pedido = nuevo.pedido;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO ventas.pedidos (empresa_id, contacto_id, oportunidad_id, estado, moneda, creado_por)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(empresa.valor())
    .bind(nuevo.contacto.valor())
    .bind(nuevo.oportunidad.map(kernel::OportunidadId::valor))
    .bind(pedido.estado().como_texto())
    .bind(pedido.moneda().como_texto())
    .bind(nuevo.creado_por.map(kernel::UsuarioId::valor))
    .fetch_one(&mut *c)
    .await
    .map_err(error_al_guardar)?;
    let mut items = Vec::with_capacity(pedido.items().len());
    for item in pedido.items() {
        let item_id: Uuid = sqlx::query_scalar(
            "INSERT INTO ventas.pedido_items (empresa_id, pedido_id, producto_id, cantidad, precio_unitario, descuento)
             VALUES ($1, $2, $3, $4, $5::bigint::numeric / 100, $6::bigint::numeric / 100) RETURNING id",
        )
        .bind(empresa.valor())
        .bind(id)
        .bind(item.producto())
        .bind(i32::try_from(item.cantidad()).map_err(|e| ErrorAlmacen::Interno(e.to_string()))?)
        .bind(item.precio_unitario().centimos())
        .bind(item.descuento().centimos())
        .fetch_one(&mut *c)
        .await
        .map_err(error_al_guardar)?;
        items.push(ItemPedidoId::desde(item_id));
    }
    auditoria::anotar(c, &auditoria::al_crear_pedido(autor, empresa, id, pedido)?).await?;
    Ok(PedidoGuardado {
        id: PedidoId::desde(id),
        items,
    })
}

impl<H: AlCambiarPedido> CrearPedido for EscrituraVentasPg<H> {
    /// Guarda el pedido, sus ítems y su auditoría en UNA transacción: si un ítem falla (producto de otra empresa, por ejemplo) no
    /// queda el pedido. Un contacto u oportunidad que no es de la empresa (o una oportunidad de otro contacto) es una
    /// referencia inválida.
    async fn crear_pedido(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        nuevo: PedidoPorGuardar<'_>,
    ) -> Result<PedidoGuardado, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let guardado = insertar_pedido(&mut tx, autor, empresa, nuevo).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(guardado)
    }
}

impl<H: AlCambiarPedido> ResolverPedido for EscrituraVentasPg<H> {
    /// El pedido del pago, con la seguridad por fila de la empresa: un pago de otra no existe.
    async fn de_pago(&self, empresa: EmpresaId, pago: PagoId) -> Result<Option<PedidoId>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let id: Option<Uuid> =
            sqlx::query_scalar("SELECT pedido_id FROM ventas.pagos WHERE empresa_id = $1 AND id = $2")
                .bind(empresa.valor())
                .bind(pago.valor())
                .fetch_optional(&mut *tx)
                .await
                .map_err(error_almacen)?;
        Ok(id.map(PedidoId::desde))
    }

    /// Los ítems del pedido por orden de creación, con la seguridad por fila de la empresa (los de otra empresa no vienen).
    async fn items_de(
        &self,
        empresa: EmpresaId,
        pedido: PedidoId,
    ) -> Result<Vec<ItemPedidoId>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let ids: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM ventas.pedido_items WHERE empresa_id = $1 AND pedido_id = $2 ORDER BY id",
        )
        .bind(empresa.valor())
        .bind(pedido.valor())
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        Ok(ids.into_iter().map(ItemPedidoId::desde).collect())
    }

    /// Las marcas de los productos del pedido del objetivo (el mismo, el de un pago o el de un reembolso), con la seguridad por
    /// fila de la empresa; `None` si el objetivo no es de ella. No bloquea nada: es para ocultar antes de decidir.
    async fn marcas_de(
        &self,
        empresa: EmpresaId,
        objetivo: Objetivo,
    ) -> Result<Option<Vec<MarcaId>>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let (sql, id) = match objetivo {
            Objetivo::Pedido(p) => ("SELECT id FROM ventas.pedidos WHERE empresa_id = $1 AND id = $2", p.valor()),
            Objetivo::Pago(g) => (
                "SELECT pedido_id FROM ventas.pagos WHERE empresa_id = $1 AND id = $2",
                g.valor(),
            ),
            Objetivo::Reembolso(r) => (
                "SELECT g.pedido_id FROM ventas.reembolsos r JOIN ventas.pagos g ON g.empresa_id = r.empresa_id AND g.id = r.pago_id
                 WHERE r.empresa_id = $1 AND r.id = $2",
                r.valor(),
            ),
        };
        let pedido: Option<Uuid> = sqlx::query_scalar(sql)
            .bind(empresa.valor())
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let Some(pedido) = pedido else { return Ok(None) };
        let marcas: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT pr.marca_id FROM ventas.pedido_items i
             JOIN ventas.productos pr ON pr.empresa_id = i.empresa_id AND pr.id = i.producto_id
             WHERE i.empresa_id = $1 AND i.pedido_id = $2",
        )
        .bind(empresa.valor())
        .bind(pedido)
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        Ok(Some(marcas.into_iter().map(MarcaId::desde).collect()))
    }
}
