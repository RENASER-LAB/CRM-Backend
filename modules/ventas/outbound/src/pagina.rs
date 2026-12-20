//! La página de pago en PostgreSQL (spec 029): encontrar un enlace por su código.

use crate::escritura::EscrituraVentasPg;
use crate::filas::{corrupto, monto};
use crate::lectura::LecturaVentasPg;
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;
use ventas_api::{EnlacePagoId, PedidoId};
use ventas_application::ports::outbound::{EnlaceAbierto, LeerEnlacePorCodigo};
use ventas_domain::{CodigoDePago, EstadoPedido, Moneda};

/// El enlace con las cifras de su pedido, tal como las suma la base.
#[derive(FromRow)]
struct FilaEnlace {
    id: Uuid,
    pedido_id: Uuid,
    monto: i64,
    vence_en: Option<OffsetDateTime>,
    estado: String,
    moneda: String,
    marcas: Vec<Uuid>,
    concepto: String,
    total: i64,
    pagado: i64,
    pagado_por_enlace: i64,
    por_revisar: bool,
}

/// Busca la empresa del código con `ventas.empresa_del_enlace` y, ya con ella fijada, lee el enlace y las cifras de su pedido en una
/// sola consulta. La usan la lectura (ver la página) y la escritura (subir la captura).
async fn por_codigo(pool: &PgPool, codigo: &CodigoDePago) -> Result<Option<EnlaceAbierto>, ErrorAlmacen> {
    let empresa: Option<Uuid> = sqlx::query_scalar("SELECT ventas.empresa_del_enlace($1)")
        .bind(codigo.como_texto())
        .fetch_one(pool)
        .await
        .map_err(error_almacen)?;
    let Some(empresa) = empresa.map(EmpresaId::desde) else {
        return Ok(None);
    };
    let mut tx = transaccion_de(pool, empresa).await?;
    let fila: Option<FilaEnlace> = sqlx::query_as(
        "SELECT e.id, e.pedido_id, (e.monto * 100)::bigint AS monto, e.vence_en, p.estado, p.moneda::text AS moneda,
                i.marcas, i.concepto, i.total,
                g.pagado - (SELECT COALESCE(SUM(r.monto) * 100, 0)::bigint
                              FROM ventas.reembolsos r JOIN ventas.pagos x ON x.empresa_id = r.empresa_id AND x.id = r.pago_id
                             WHERE r.empresa_id = e.empresa_id AND x.pedido_id = e.pedido_id AND r.aprobado_por IS NOT NULL)
                  AS pagado,
                g.pagado_por_enlace, g.por_revisar
         FROM ventas.enlaces_pago e
         JOIN ventas.pedidos p ON p.empresa_id = e.empresa_id AND p.id = e.pedido_id
         CROSS JOIN LATERAL (
             SELECT array_agg(DISTINCT q.marca_id) AS marcas, string_agg(q.nombre, ', ' ORDER BY x.id) AS concepto,
                    (SUM(x.precio_unitario * x.cantidad - x.descuento) * 100)::bigint AS total
             FROM ventas.pedido_items x JOIN ventas.productos q ON q.empresa_id = x.empresa_id AND q.id = x.producto_id
             WHERE x.empresa_id = e.empresa_id AND x.pedido_id = e.pedido_id) i
         CROSS JOIN LATERAL (
             SELECT (COALESCE(SUM(x.monto) FILTER (WHERE x.estado = 'aprobado'), 0) * 100)::bigint AS pagado,
                    (COALESCE(SUM(x.monto) FILTER (WHERE x.estado = 'aprobado' AND x.enlace_pago_id = e.id), 0) * 100)::bigint
                      AS pagado_por_enlace,
                    COALESCE(bool_or(x.estado = 'por_revisar'), false) AS por_revisar
             FROM ventas.pagos x WHERE x.empresa_id = e.empresa_id AND x.pedido_id = e.pedido_id) g
         WHERE e.empresa_id = $1 AND e.id_externo = $2",
    )
    .bind(empresa.valor())
    .bind(codigo.como_texto())
    .fetch_optional(&mut *tx)
    .await
    .map_err(error_almacen)?;
    fila.map(|f| a_enlace(empresa, f)).transpose()
}

/// Pasa la fila a lo que pide el caso de uso; la marca solo se dice si es una sola.
fn a_enlace(empresa: EmpresaId, f: FilaEnlace) -> Result<EnlaceAbierto, ErrorAlmacen> {
    let moneda = Moneda::desde_texto(&f.moneda).map_err(corrupto)?;
    Ok(EnlaceAbierto {
        empresa,
        pedido: PedidoId::desde(f.pedido_id),
        enlace: EnlacePagoId::desde(f.id),
        marca: match f.marcas[..] {
            [unica] => Some(MarcaId::desde(unica)),
            _ => None,
        },
        concepto: f.concepto,
        monto: monto(f.monto, moneda)?,
        pagado_por_enlace: monto(f.pagado_por_enlace, moneda)?,
        vence_en: f.vence_en,
        estado_pedido: EstadoPedido::desde_texto(&f.estado).map_err(corrupto)?,
        total: monto(f.total, moneda)?,
        pagado: monto(f.pagado, moneda)?,
        por_revisar: f.por_revisar,
    })
}

impl LeerEnlacePorCodigo for LecturaVentasPg {
    /// Ver [`por_codigo`].
    async fn por_codigo(&self, codigo: &CodigoDePago) -> Result<Option<EnlaceAbierto>, ErrorAlmacen> {
        por_codigo(self.pool(), codigo).await
    }
}

impl<H: Send + Sync> LeerEnlacePorCodigo for EscrituraVentasPg<H> {
    /// Ver [`por_codigo`].
    async fn por_codigo(&self, codigo: &CodigoDePago) -> Result<Option<EnlaceAbierto>, ErrorAlmacen> {
        por_codigo(&self.pool, codigo).await
    }
}
