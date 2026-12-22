//! Lado de las consultas del adaptador de ventas: lee en PostgreSQL con seguridad por fila y devuelve cifras y filas de lectura,
//! sin cargar entidades del dominio ni escribir. Implementa [`LeerCobros`], [`LeerProductos`], [`LeerCompras`] y
//! [`LeerReembolsos`]. Los montos salen en céntimos.

use crate::auditoria::SQL_LEER;
use crate::filas::{FilaProductoConId, corrupto, monto};
use kernel::{
    ConsultaAuditoria, ContactoId, CursorAuditoria, EmpresaId, ErrorAlmacen, Limite, MarcaId,
    RegistroAuditoria, UsuarioId,
};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;
use ventas_api::{ItemPedidoId, PagoId, PedidoId, ProductoId, ReembolsoId, ReembolsoPorAprobar};
use ventas_application::ports::outbound::{
    CifrasDeCobro, ComprobanteDePago, LeerCobros, LeerCompras, LeerComprobantes, LeerProductos,
    LeerReembolsos, PagoDeCifras, PreguntaDeCompra, ProductoDeLista,
};
use ventas_domain::{EstadoPago, Moneda, TipoProducto, Via};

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

    /// El pool, para las lecturas que viven en otro archivo del módulo.
    pub(crate) fn pool(&self) -> &PgPool {
        &self.pool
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
    enlaces: i64,
    anulado: bool,
}

/// Un pago de un pedido con lo que ya se pidió devolver de él.
#[derive(FromRow)]
struct FilaPagoDeCifras {
    pedido_id: Uuid,
    id: Uuid,
    via: String,
    monto: i64,
    estado: String,
    recibido_en: OffsetDateTime,
    comprobante_id: Option<Uuid>,
    reembolsado: i64,
}

impl LeerCobros for LecturaVentasPg {
    /// Las cifras del pedido de cada ítem en DOS consultas para todos los ítems (sin N+1): una con el total, lo pagado (pagos
    /// aprobados menos reembolsos aprobados) y los enlaces, y otra con los pagos de esos pedidos. Los ítems de otra empresa no
    /// aparecen (seguridad por fila).
    async fn cifras_de_items(
        &self,
        empresa: EmpresaId,
        items: &[ItemPedidoId],
    ) -> Result<Vec<CifrasDeCobro>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let ids: Vec<Uuid> = items.iter().map(|i| i.valor()).collect();
        let filas: Vec<FilaCifras> = sqlx::query_as(
            "SELECT i.id AS item, i.pedido_id AS pedido, p.moneda::text AS moneda, p.estado = 'anulado' AS anulado,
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
                      AS enlace_enviado,
                    (SELECT count(*) FROM ventas.enlaces_pago e
                      WHERE e.empresa_id = i.empresa_id AND e.pedido_id = i.pedido_id) AS enlaces
             FROM ventas.pedido_items i JOIN ventas.pedidos p ON p.empresa_id = i.empresa_id AND p.id = i.pedido_id
             WHERE i.empresa_id = $1 AND i.id = ANY($2) ORDER BY i.id",
        )
        .bind(empresa.valor())
        .bind(&ids)
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        let pedidos: Vec<Uuid> = filas.iter().map(|f| f.pedido).collect();
        let pagos: Vec<FilaPagoDeCifras> = sqlx::query_as(
            "SELECT g.pedido_id, g.id, g.via, (g.monto * 100)::bigint AS monto, g.estado, g.recibido_en, g.comprobante_id,
                    (COALESCE((SELECT SUM(r.monto) FROM ventas.reembolsos r
                                WHERE r.empresa_id = g.empresa_id AND r.pago_id = g.id AND r.rechazado_por IS NULL), 0) * 100)::bigint AS reembolsado
             FROM ventas.pagos g WHERE g.empresa_id = $1 AND g.pedido_id = ANY($2) ORDER BY g.recibido_en, g.id",
        )
        .bind(empresa.valor())
        .bind(&pedidos)
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        filas
            .into_iter()
            .map(|f| {
                let moneda = Moneda::desde_texto(&f.moneda).map_err(corrupto)?;
                let suyos = pagos.iter().filter(|g| g.pedido_id == f.pedido);
                Ok(CifrasDeCobro {
                    item: ItemPedidoId::desde(f.item),
                    pedido: PedidoId::desde(f.pedido),
                    total: monto(f.total, moneda)?,
                    pagado: monto(f.pagado, moneda)?,
                    enlace_enviado: f.enlace_enviado,
                    enlaces: u32::try_from(f.enlaces).map_err(corrupto)?,
                    pagos: suyos.map(|g| pago_de(g, moneda)).collect::<Result<_, _>>()?,
                    anulado: f.anulado,
                })
            })
            .collect()
    }
}

/// Arma el pago de una fila de lectura con la moneda de su pedido.
fn pago_de(g: &FilaPagoDeCifras, moneda: Moneda) -> Result<PagoDeCifras, ErrorAlmacen> {
    Ok(PagoDeCifras {
        id: g.id,
        via: Via::desde_texto(&g.via).map_err(corrupto)?,
        monto: monto(g.monto, moneda)?,
        estado: EstadoPago::desde_texto(&g.estado).map_err(corrupto)?,
        recibido_en: g.recibido_en,
        comprobante: g.comprobante_id,
        reembolsado: monto(g.reembolsado, moneda)?,
    })
}

impl LeerProductos for LecturaVentasPg {
    /// Los productos pedidos que existen en la empresa, en una sola consulta.
    async fn de_ids(
        &self,
        empresa: EmpresaId,
        ids: &[ProductoId],
    ) -> Result<Vec<ProductoDeLista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let ids: Vec<Uuid> = ids.iter().map(|i| i.valor()).collect();
        let sql = concat!(
            "SELECT id, ",
            columnas_de_producto!(),
            " FROM ventas.productos WHERE empresa_id = $1 AND id = ANY($2) ORDER BY creado_en DESC, id DESC"
        );
        let filas: Vec<FilaProductoConId> = sqlx::query_as(sql)
            .bind(empresa.valor())
            .bind(&ids)
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        filas.into_iter().map(|f| f.fila.a_lista(f.id)).collect()
    }

    /// Los productos de una clase de las marcas dadas (`None` = todas), del más nuevo al más viejo.
    async fn por_marcas(
        &self,
        empresa: EmpresaId,
        tipo: TipoProducto,
        marcas: Option<&[MarcaId]>,
    ) -> Result<Vec<ProductoDeLista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let marcas: Option<Vec<Uuid>> = marcas.map(|m| m.iter().map(|x| x.valor()).collect());
        let sql = concat!(
            "SELECT id, ",
            columnas_de_producto!(),
            " FROM ventas.productos WHERE empresa_id = $1 AND tipo = $2 AND ($3::uuid[] IS NULL OR marca_id = ANY($3))
              ORDER BY creado_en DESC, id DESC"
        );
        let filas: Vec<FilaProductoConId> = sqlx::query_as(sql)
            .bind(empresa.valor())
            .bind(tipo.como_texto())
            .bind(marcas)
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        filas.into_iter().map(|f| f.fila.a_lista(f.id)).collect()
    }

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

impl LeerCompras for LecturaVentasPg {
    /// De esas preguntas, las que se cumplen, en una sola consulta: el contacto tiene un pedido no anulado, hecho después de
    /// `despues_de`, con un ítem de un producto distinto del evento y con un pago aprobado.
    async fn compraron_despues(
        &self,
        empresa: EmpresaId,
        preguntas: &[PreguntaDeCompra],
    ) -> Result<Vec<PreguntaDeCompra>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let eventos: Vec<Uuid> = preguntas.iter().map(|p| p.evento.valor()).collect();
        let contactos: Vec<Uuid> = preguntas.iter().map(|p| p.contacto.valor()).collect();
        let momentos: Vec<OffsetDateTime> = preguntas.iter().map(|p| p.despues_de).collect();
        let filas: Vec<(Uuid, Uuid, OffsetDateTime)> = sqlx::query_as(
            "SELECT q.evento, q.contacto, q.despues_de
             FROM unnest($2::uuid[], $3::uuid[], $4::timestamptz[]) AS q(evento, contacto, despues_de)
             WHERE EXISTS (
                 SELECT 1 FROM ventas.pedidos pe
                 JOIN ventas.pedido_items i ON i.empresa_id = pe.empresa_id AND i.pedido_id = pe.id
                 JOIN ventas.pagos g ON g.empresa_id = pe.empresa_id AND g.pedido_id = pe.id AND g.estado = 'aprobado'
                 WHERE pe.empresa_id = $1 AND pe.contacto_id = q.contacto AND pe.estado <> 'anulado'
                   AND i.producto_id <> q.evento AND pe.creado_en > q.despues_de)",
        )
        .bind(empresa.valor())
        .bind(&eventos)
        .bind(&contactos)
        .bind(&momentos)
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        Ok(filas
            .into_iter()
            .map(|(evento, contacto, despues_de)| PreguntaDeCompra {
                evento: ProductoId::desde(evento),
                contacto: ContactoId::desde(contacto),
                despues_de,
            })
            .collect())
    }
}

/// Una devolución por aprobar tal como la lee la base, con el pedido de su pago.
#[derive(FromRow)]
struct FilaReembolso {
    id: Uuid,
    pago_id: Uuid,
    contacto_id: Uuid,
    producto: Uuid,
    nombre_producto: String,
    monto: i64,
    moneda: String,
    motivo: String,
    solicitado_por: Uuid,
    creado_en: OffsetDateTime,
}

impl LeerReembolsos for LecturaVentasPg {
    /// Las devoluciones sin aprobar ni rechazar en una sola consulta: una fila por devolución aunque el pedido tenga varios
    /// productos, y solo si todos son de las marcas dadas.
    async fn por_aprobar(
        &self,
        empresa: EmpresaId,
        marcas: Option<&[MarcaId]>,
        limite: Limite,
    ) -> Result<Vec<ReembolsoPorAprobar>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let marcas: Option<Vec<Uuid>> = marcas.map(|m| m.iter().map(|x| x.valor()).collect());
        let filas: Vec<FilaReembolso> = sqlx::query_as(
            "SELECT r.id, r.pago_id, p.contacto_id, (array_agg(pr.id ORDER BY i.id))[1] AS producto,
                    string_agg(pr.nombre, ', ' ORDER BY i.id) AS nombre_producto, (r.monto * 100)::bigint AS monto,
                    p.moneda::text AS moneda, r.motivo, r.solicitado_por, r.creado_en
             FROM ventas.reembolsos r
             JOIN ventas.pagos g ON g.empresa_id = r.empresa_id AND g.id = r.pago_id
             JOIN ventas.pedidos p ON p.empresa_id = g.empresa_id AND p.id = g.pedido_id
             JOIN ventas.pedido_items i ON i.empresa_id = p.empresa_id AND i.pedido_id = p.id
             JOIN ventas.productos pr ON pr.empresa_id = i.empresa_id AND pr.id = i.producto_id
             WHERE r.empresa_id = $1 AND r.aprobado_por IS NULL AND r.rechazado_por IS NULL
             GROUP BY r.id, p.id
             HAVING $2::uuid[] IS NULL OR bool_and(pr.marca_id = ANY($2))
             ORDER BY r.creado_en, r.id LIMIT $3",
        )
        .bind(empresa.valor())
        .bind(marcas)
        .bind(i64::from(limite.valor()))
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        Ok(filas
            .into_iter()
            .map(|f| ReembolsoPorAprobar {
                id: ReembolsoId::desde(f.id),
                pago: PagoId::desde(f.pago_id),
                contacto: ContactoId::desde(f.contacto_id),
                producto: ProductoId::desde(f.producto),
                nombre_producto: f.nombre_producto,
                monto_centimos: f.monto,
                moneda: f.moneda,
                motivo: f.motivo,
                solicitado_por: UsuarioId::desde(f.solicitado_por),
                solicitado_en: f.creado_en,
            })
            .collect())
    }
}

impl LeerComprobantes for LecturaVentasPg {
    /// El comprobante del pago y las marcas de los productos de su pedido, en una consulta; `None` si el pago no es de la empresa.
    async fn del_pago(
        &self,
        empresa: EmpresaId,
        pago: PagoId,
    ) -> Result<Option<ComprobanteDePago>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<(Option<Uuid>, Vec<Uuid>)> = sqlx::query_as(
            "SELECT g.comprobante_id,
                    COALESCE((SELECT array_agg(DISTINCT pr.marca_id) FROM ventas.pedido_items i
                               JOIN ventas.productos pr ON pr.empresa_id = i.empresa_id AND pr.id = i.producto_id
                              WHERE i.empresa_id = g.empresa_id AND i.pedido_id = g.pedido_id), '{}') AS marcas
             FROM ventas.pagos g WHERE g.empresa_id = $1 AND g.id = $2",
        )
        .bind(empresa.valor())
        .bind(pago.valor())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        Ok(fila.map(|(comprobante, marcas)| ComprobanteDePago {
            comprobante,
            marcas: marcas.into_iter().map(MarcaId::desde).collect(),
        }))
    }
}

impl ConsultaAuditoria for LecturaVentasPg {
    /// La auditoría de la empresa en `ventas.auditoria`, con [`plataforma::auditoria::leer`]: una página por cursor
    /// `(creado_en, id)` dentro de una transacción fijada a la empresa. Solo lee. La junta `apps/api` con la de los demás módulos.
    async fn auditoria(
        &self,
        empresa: EmpresaId,
        despues: Option<CursorAuditoria>,
        limite: Limite,
    ) -> Result<Vec<RegistroAuditoria>, ErrorAlmacen> {
        plataforma::auditoria::leer(&self.pool, SQL_LEER, empresa, despues, limite).await
    }
}
