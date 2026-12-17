//! Las filas que leen las sentencias de escritura y cómo se vuelven tipos del dominio. Los montos salen de la base en céntimos
//! (`(columna * 100)::bigint`): ningún `numeric` cruza a Rust, así que no hay decimales flotantes.

use kernel::{ErrorAlmacen, MarcaId, UsuarioId};
use sqlx::FromRow;
use time::OffsetDateTime;
use uuid::Uuid;
use ventas_api::{ProductoId, ReembolsoId};
use ventas_application::ports::outbound::{ProductoDeLista, ReembolsoCargado};
use ventas_domain::{
    EstadoPago, EstadoPedido, EstadoProducto, ItemPedido, Moneda, Monto, Pago, PagoGuardado, Pedido,
    Producto, Rechazo, Reembolso, TipoProducto, Via,
};

/// Un dato guardado que ya no cumple su regla es una falla nuestra: interno, nunca un error de quien pidió.
pub(crate) fn corrupto(e: impl std::fmt::Display) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("dato de ventas inválido en la base: {e}"))
}

/// Un monto leído en céntimos con su moneda.
pub(crate) fn monto(centimos: i64, moneda: Moneda) -> Result<Monto, ErrorAlmacen> {
    Monto::nuevo(centimos, moneda).map_err(corrupto)
}

/// Un producto tal como está en la base.
#[derive(FromRow)]
pub(crate) struct FilaProducto {
    nombre: String,
    tipo: String,
    precio: i64,
    moneda: String,
    estado: String,
    marca_id: Uuid,
    responsable_id: Option<Uuid>,
}

impl FilaProducto {
    /// Arma la fila de lista con lo guardado: lo que leen las consultas, sin pasar por el dominio.
    pub(crate) fn a_lista(self, id: Uuid) -> Result<ProductoDeLista, ErrorAlmacen> {
        let moneda = Moneda::desde_texto(&self.moneda).map_err(corrupto)?;
        Ok(ProductoDeLista {
            id: ProductoId::desde(id),
            marca: MarcaId::desde(self.marca_id),
            responsable: self.responsable_id.map(UsuarioId::desde),
            nombre: self.nombre,
            tipo: TipoProducto::desde_texto(&self.tipo).map_err(corrupto)?,
            precio: monto(self.precio, moneda)?,
            estado: EstadoProducto::desde_texto(&self.estado).map_err(corrupto)?,
        })
    }

    /// Arma el producto del dominio con lo guardado.
    pub(crate) fn a_dominio(self) -> Result<Producto, ErrorAlmacen> {
        let moneda = Moneda::desde_texto(&self.moneda).map_err(corrupto)?;
        Ok(Producto::desde_guardado(
            self.nombre,
            TipoProducto::desde_texto(&self.tipo).map_err(corrupto)?,
            monto(self.precio, moneda)?,
            EstadoProducto::desde_texto(&self.estado).map_err(corrupto)?,
            MarcaId::desde(self.marca_id),
            self.responsable_id.map(UsuarioId::desde),
        ))
    }
}

/// Un producto con su id, para leer varios a la vez.
#[derive(FromRow)]
pub(crate) struct FilaProductoConId {
    pub id: Uuid,
    #[sqlx(flatten)]
    pub fila: FilaProducto,
}

/// Una línea de un pedido.
#[derive(FromRow)]
pub(crate) struct FilaItem {
    pub id: Uuid,
    pub producto_id: Uuid,
    cantidad: i32,
    precio: i64,
    descuento: i64,
}

/// Un pago tal como está en la base.
#[derive(FromRow)]
pub(crate) struct FilaPago {
    id: Uuid,
    via: String,
    monto: i64,
    estado: String,
    recibido_en: OffsetDateTime,
    revisado_por: Option<Uuid>,
    revisado_en: Option<OffsetDateTime>,
}

/// Un reembolso tal como está en la base.
#[derive(FromRow)]
pub(crate) struct FilaReembolso {
    id: Uuid,
    pago_id: Uuid,
    monto: i64,
    motivo: String,
    solicitado_por: Uuid,
    aprobado_por: Option<Uuid>,
    aprobado_en: Option<OffsetDateTime>,
    rechazado_por: Option<Uuid>,
    rechazado_en: Option<OffsetDateTime>,
    motivo_rechazo: Option<String>,
}

/// Arma el pedido del dominio con su estado, su moneda y sus líneas.
pub(crate) fn pedido_de(estado: &str, moneda: &str, items: Vec<FilaItem>) -> Result<Pedido, ErrorAlmacen> {
    let moneda = Moneda::desde_texto(moneda).map_err(corrupto)?;
    let lineas = items
        .into_iter()
        .map(|f| {
            let cantidad = u32::try_from(f.cantidad).map_err(corrupto)?;
            ItemPedido::nuevo(
                f.producto_id,
                cantidad,
                monto(f.precio, moneda)?,
                monto(f.descuento, moneda)?,
            )
            .map_err(corrupto)
        })
        .collect::<Result<Vec<_>, ErrorAlmacen>>()?;
    Pedido::desde_guardado(
        moneda,
        EstadoPedido::desde_texto(estado).map_err(corrupto)?,
        lineas,
    )
    .map_err(corrupto)
}

/// Arma los pagos del dominio, en el orden leído.
pub(crate) fn pagos_de(filas: Vec<FilaPago>, moneda: Moneda) -> Result<Vec<Pago>, ErrorAlmacen> {
    filas
        .into_iter()
        .map(|f| {
            Ok(Pago::desde_guardado(PagoGuardado {
                id: f.id,
                via: Via::desde_texto(&f.via).map_err(corrupto)?,
                monto: monto(f.monto, moneda)?,
                estado: EstadoPago::desde_texto(&f.estado).map_err(corrupto)?,
                recibido_en: f.recibido_en,
                revisado_por: f.revisado_por.map(UsuarioId::desde),
                revisado_en: f.revisado_en,
            }))
        })
        .collect()
}

/// Arma los reembolsos del dominio, en el orden leído.
pub(crate) fn reembolsos_de(
    filas: Vec<FilaReembolso>,
    moneda: Moneda,
) -> Result<Vec<ReembolsoCargado>, ErrorAlmacen> {
    filas
        .into_iter()
        .map(|f| {
            let aprobado = f
                .aprobado_por
                .zip(f.aprobado_en)
                .map(|(por, en)| (UsuarioId::desde(por), en));
            let rechazado = match (f.rechazado_por, f.rechazado_en, f.motivo_rechazo) {
                (Some(por), Some(en), Some(motivo)) => Some(Rechazo {
                    por: UsuarioId::desde(por),
                    en,
                    motivo,
                }),
                (None, None, None) => None,
                _ => return Err(corrupto("un rechazo de reembolso a medias")),
            };
            Ok(ReembolsoCargado {
                id: ReembolsoId::desde(f.id),
                reembolso: Reembolso::desde_guardado(
                    f.pago_id,
                    monto(f.monto, moneda)?,
                    f.motivo,
                    UsuarioId::desde(f.solicitado_por),
                    aprobado,
                    rechazado,
                ),
            })
        })
        .collect()
}
