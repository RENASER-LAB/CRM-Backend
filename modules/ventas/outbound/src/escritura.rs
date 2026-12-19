//! Lado de los comandos del adaptador de ventas: escribe en PostgreSQL con seguridad por fila. Toda operación corre en una
//! transacción fijada a su empresa ([`transaccion_de`]): las políticas solo dejan ver y escribir esa empresa. Este archivo tiene
//! el adaptador y los productos; los pedidos están en `pedidos.rs` y los cambios bajo bloqueo en `actualizar.rs`. Cada cambio
//! anota su fila de `ventas.auditoria` en la MISMA transacción.

use crate::auditoria;
use crate::enganche::{AlCambiarPedido, SinEnganche};
use crate::filas::{FilaProducto, FilaProductoConId};
use kernel::{Autor, EmpresaId, ErrorAlmacen};
use plataforma::bd::{error_almacen, transaccion_de, viola_foranea};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;
use ventas_api::ProductoId;
use ventas_application::ports::outbound::{CargarProductos, ErrorGuardar, GuardarProducto, ProductoCargado};
use ventas_domain::{ErrorVentas, Producto};

/// Escritura de ventas en PostgreSQL. `H` es el enganche que reacciona a un cambio de pedido dentro de su transacción
/// ([`AlCambiarPedido`]); por defecto no hace nada.
#[derive(Clone)]
pub struct EscrituraVentasPg<H = SinEnganche> {
    pub(crate) pool: PgPool,
    pub(crate) enganche: H,
}

impl EscrituraVentasPg<SinEnganche> {
    /// Arma el adaptador sin enganche sobre el pool de `crm_app`; lo crea `apps/api` y lo reciben los servicios como almacén.
    pub fn nuevo(pool: PgPool) -> Self {
        Self {
            pool,
            enganche: SinEnganche,
        }
    }
}

impl<H> EscrituraVentasPg<H> {
    /// Arma el adaptador con un enganche (por ejemplo, el de eventos que confirma la inscripción). Lo usa `apps/api` (T5).
    pub fn con_enganche(pool: PgPool, enganche: H) -> Self {
        Self { pool, enganche }
    }
}

/// Traduce el error de escribir por el nombre de su restricción: lo que no es de la empresa, la operación repetida y la regla
/// del aprobador distinto. Lo usan todos los archivos de escritura.
pub(crate) fn error_al_guardar(e: sqlx::Error) -> ErrorGuardar {
    const REFERENCIAS: [(&str, &str); 12] = [
        ("productos_marca", "la marca"),
        ("productos_responsable", "el responsable"),
        ("pedidos_contacto", "el contacto"),
        ("pedidos_oportunidad", "la oportunidad"),
        ("pedidos_creado_por", "la persona que lo creó"),
        ("pedido_items_producto", "el producto"),
        ("pagos_enlace", "el enlace de pago"),
        ("pagos_comprobante", "el comprobante"),
        ("pagos_revisado_por", "la persona que lo revisó"),
        ("reembolsos_solicitado_por", "la persona que lo pidió"),
        ("reembolsos_aprobado_por", "la persona que lo aprobó"),
        ("reembolsos_rechazado_por", "la persona que lo rechazó"),
    ];
    if plataforma::bd::viola_unica(&e, "pagos_operacion_unica") {
        return ErrorGuardar::OperacionRepetida;
    }
    if let Some((_, que)) = REFERENCIAS.iter().find(|(c, _)| viola_foranea(&e, c)) {
        return ErrorGuardar::ReferenciaInvalida(que);
    }
    if matches!(&e, sqlx::Error::Database(d) if d.is_check_violation() && d.constraint() == Some("reembolsos_aprobador_distinto"))
    {
        return ErrorGuardar::Dominio(ErrorVentas::AprobadorEsSolicitante);
    }
    ErrorGuardar::Almacen(error_almacen(e))
}

/// Inserta el producto y anota «crear» con la conexión de una transacción ya abierta y fijada a la empresa; no la confirma. La
/// usan [`GuardarProducto::crear`] (que abre la suya) y `en_transaccion` (que usa la de eventos). Una marca o un responsable de
/// otra empresa es una referencia inválida.
pub(crate) async fn insertar_producto(
    c: &mut PgConnection,
    autor: &Autor,
    empresa: EmpresaId,
    p: &Producto,
) -> Result<ProductoId, ErrorGuardar> {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO ventas.productos (empresa_id, marca_id, responsable_id, nombre, tipo, precio, moneda, estado)
         VALUES ($1, $2, $3, $4, $5, $6::bigint::numeric / 100, $7, $8) RETURNING id",
    )
    .bind(empresa.valor())
    .bind(p.marca().valor())
    .bind(p.responsable().map(kernel::UsuarioId::valor))
    .bind(p.nombre())
    .bind(p.tipo().como_texto())
    .bind(p.precio().centimos())
    .bind(p.precio().moneda().como_texto())
    .bind(p.estado().como_texto())
    .fetch_one(&mut *c)
    .await
    .map_err(error_al_guardar)?;
    auditoria::anotar(c, &auditoria::al_crear_producto(autor, empresa, id, p)?).await?;
    Ok(ProductoId::desde(id))
}

/// Lee los productos pedidos con la conexión dada (la seguridad por fila de su empresa); los que no son de ella no aparecen.
/// La usan [`CargarProductos::cargar`] y `en_transaccion`.
pub(crate) async fn cargar_productos(
    c: &mut PgConnection,
    empresa: EmpresaId,
    ids: &[ProductoId],
) -> Result<Vec<ProductoCargado>, ErrorAlmacen> {
    let ids: Vec<Uuid> = ids.iter().map(|i| i.valor()).collect();
    let sql = concat!(
        "SELECT id, ",
        columnas_de_producto!(),
        " FROM ventas.productos WHERE empresa_id = $1 AND id = ANY($2)"
    );
    let filas: Vec<FilaProductoConId> = sqlx::query_as(sql)
        .bind(empresa.valor())
        .bind(&ids)
        .fetch_all(&mut *c)
        .await
        .map_err(error_almacen)?;
    filas
        .into_iter()
        .map(|f| {
            Ok(ProductoCargado {
                id: ProductoId::desde(f.id),
                producto: f.fila.a_dominio()?,
            })
        })
        .collect()
}

/// Bloquea la fila del producto (`FOR UPDATE`), aplica `cambiar` con el dominio, guarda solo lo que cambió y anota su auditoría, con
/// la conexión de una transacción ya abierta y fijada a la empresa; no la confirma. La usan [`GuardarProducto::actualizar`] y
/// `en_transaccion`. `NoExiste` si el producto no es de la empresa.
pub(crate) async fn actualizar_producto<F>(
    c: &mut PgConnection,
    autor: &Autor,
    empresa: EmpresaId,
    producto: ProductoId,
    cambiar: F,
) -> Result<Producto, ErrorGuardar>
where
    F: FnOnce(&mut Producto) -> Result<(), ErrorVentas> + Send,
{
    let sql = concat!(
        "SELECT ",
        columnas_de_producto!(),
        " FROM ventas.productos WHERE empresa_id = $1 AND id = $2 FOR UPDATE"
    );
    let fila: FilaProducto = sqlx::query_as(sql)
        .bind(empresa.valor())
        .bind(producto.valor())
        .fetch_optional(&mut *c)
        .await
        .map_err(error_almacen)?
        .ok_or(ErrorGuardar::NoExiste("el producto"))?;
    let antes = fila.a_dominio()?;
    let mut despues = antes.clone();
    cambiar(&mut despues)?;
    sqlx::query(
        "UPDATE ventas.productos SET nombre = $3, precio = $4::bigint::numeric / 100, responsable_id = $5, estado = $6
         WHERE empresa_id = $1 AND id = $2",
    )
    .bind(empresa.valor())
    .bind(producto.valor())
    .bind(despues.nombre())
    .bind(despues.precio().centimos())
    .bind(despues.responsable().map(kernel::UsuarioId::valor))
    .bind(despues.estado().como_texto())
    .execute(&mut *c)
    .await
    .map_err(error_al_guardar)?;
    if let Some(evento) = auditoria::al_cambiar_producto(autor, empresa, producto.valor(), &antes, &despues)?
    {
        auditoria::anotar(c, &evento).await?;
    }
    Ok(despues)
}

impl<H: AlCambiarPedido> GuardarProducto for EscrituraVentasPg<H> {
    /// Guarda el producto y anota «crear» en una transacción. Una marca o un responsable de otra empresa es una referencia inválida.
    async fn crear(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        p: &Producto,
    ) -> Result<ProductoId, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let id = insertar_producto(&mut tx, autor, empresa, p).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(id)
    }

    /// Bloquea la fila del producto (`FOR UPDATE`), aplica el cambio con el dominio, guarda solo lo que cambió y anota la
    /// auditoría. `NoExiste` si el producto no es de la empresa.
    async fn actualizar<F>(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        producto: ProductoId,
        cambiar: F,
    ) -> Result<Producto, ErrorGuardar>
    where
        F: FnOnce(&mut Producto) -> Result<(), ErrorVentas> + Send,
    {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let despues = actualizar_producto(&mut tx, autor, empresa, producto, cambiar).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(despues)
    }
}

impl<H: AlCambiarPedido> CargarProductos for EscrituraVentasPg<H> {
    /// Lee los productos pedidos con la seguridad por fila de la empresa; los que no son de ella no aparecen.
    async fn cargar(
        &self,
        empresa: EmpresaId,
        ids: &[ProductoId],
    ) -> Result<Vec<ProductoCargado>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        cargar_productos(&mut tx, empresa, ids).await
    }
}
