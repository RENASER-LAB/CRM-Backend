//! Cambiar un pedido bajo bloqueo: el corazón de la concurrencia de ventas. En UNA transacción corta se bloquea el pedido
//! (`FOR UPDATE`), se carga con sus pagos y reembolsos, el caso de uso decide el [`Cambio`] con el dominio, se escribe con su
//! auditoría, se avisa al enganche [`AlCambiarPedido`] y recién entonces se confirma. Dos operaciones a la vez sobre el mismo
//! pedido (revisar pagos, reembolsar, anular) se turnan en el bloqueo; si el enganche falla, no queda nada (ARCH-06).

use crate::auditoria;
use crate::enganche::{AlCambiarPedido, CambioDePedido, ItemDelPedido, TipoDeCambio};
use crate::escritura::{EscrituraVentasPg, error_al_guardar};
use crate::filas::{FilaItem, FilaPago, FilaReembolso, corrupto, pagos_de, pedido_de, reembolsos_de};
use kernel::{Autor, EmpresaId, ErrorAlmacen};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::PgConnection;
use uuid::Uuid;
use ventas_api::{ItemPedidoId, PagoId, PedidoId, ProductoId, ReembolsoId};
use ventas_application::ports::outbound::{ActualizarPedido, Cambio, ErrorGuardar, Objetivo, PedidoCargado};
use ventas_domain::{ErrorVentas, EstadoPago, EstadoPedido, Pago};

/// Lo leído de un pedido: lo que ven las reglas y los ítems que se le cuentan al enganche.
struct Leido {
    cargado: PedidoCargado,
    items: Vec<ItemDelPedido>,
}

/// Bloquea el pedido que corresponde al objetivo y devuelve su id; `NoExiste` si no es de la empresa.
async fn bloquear(
    c: &mut PgConnection,
    empresa: EmpresaId,
    objetivo: Objetivo,
) -> Result<PedidoId, ErrorGuardar> {
    let (sql, id) = match objetivo {
        Objetivo::Pedido(p) => (
            "SELECT id FROM ventas.pedidos WHERE empresa_id = $1 AND id = $2 FOR UPDATE",
            p.valor(),
        ),
        Objetivo::Pago(g) => (
            "SELECT p.id FROM ventas.pedidos p JOIN ventas.pagos g ON g.empresa_id = p.empresa_id AND g.pedido_id = p.id
             WHERE g.empresa_id = $1 AND g.id = $2 FOR UPDATE OF p",
            g.valor(),
        ),
        Objetivo::Reembolso(r) => (
            "SELECT p.id FROM ventas.pedidos p
             JOIN ventas.pagos g ON g.empresa_id = p.empresa_id AND g.pedido_id = p.id
             JOIN ventas.reembolsos r ON r.empresa_id = g.empresa_id AND r.pago_id = g.id
             WHERE r.empresa_id = $1 AND r.id = $2 FOR UPDATE OF p",
            r.valor(),
        ),
    };
    let fila: Option<Uuid> = sqlx::query_scalar(sql)
        .bind(empresa.valor())
        .bind(id)
        .fetch_optional(c)
        .await
        .map_err(error_almacen)?;
    fila.map(PedidoId::desde)
        .ok_or(ErrorGuardar::NoExiste("el pedido"))
}

/// Carga el pedido ya bloqueado con sus ítems, pagos y reembolsos (en céntimos, ningún `numeric` cruza a Rust).
async fn cargar(c: &mut PgConnection, empresa: EmpresaId, pedido: PedidoId) -> Result<Leido, ErrorAlmacen> {
    let (estado, moneda): (String, String) =
        sqlx::query_as("SELECT estado, moneda::text FROM ventas.pedidos WHERE empresa_id = $1 AND id = $2")
            .bind(empresa.valor())
            .bind(pedido.valor())
            .fetch_one(&mut *c)
            .await
            .map_err(error_almacen)?;
    let items: Vec<FilaItem> = sqlx::query_as(
        "SELECT id, producto_id, cantidad, (precio_unitario * 100)::bigint AS precio, (descuento * 100)::bigint AS descuento
         FROM ventas.pedido_items WHERE empresa_id = $1 AND pedido_id = $2 ORDER BY id",
    )
    .bind(empresa.valor())
    .bind(pedido.valor())
    .fetch_all(&mut *c)
    .await
    .map_err(error_almacen)?;
    let para_el_enganche = items
        .iter()
        .map(|f| ItemDelPedido {
            item: ItemPedidoId::desde(f.id),
            producto: ProductoId::desde(f.producto_id),
        })
        .collect();
    let pagos: Vec<FilaPago> = sqlx::query_as(
        "SELECT id, via, (monto * 100)::bigint AS monto, estado, recibido_en, revisado_por, revisado_en
         FROM ventas.pagos WHERE empresa_id = $1 AND pedido_id = $2 ORDER BY recibido_en, id",
    )
    .bind(empresa.valor())
    .bind(pedido.valor())
    .fetch_all(&mut *c)
    .await
    .map_err(error_almacen)?;
    let reembolsos: Vec<FilaReembolso> = sqlx::query_as(
        "SELECT r.id, r.pago_id, (r.monto * 100)::bigint AS monto, r.motivo, r.solicitado_por, r.aprobado_por, r.aprobado_en,
                r.rechazado_por, r.rechazado_en, r.motivo_rechazo
         FROM ventas.reembolsos r JOIN ventas.pagos g ON g.empresa_id = r.empresa_id AND g.id = r.pago_id
         WHERE r.empresa_id = $1 AND g.pedido_id = $2 ORDER BY r.creado_en, r.id",
    )
    .bind(empresa.valor())
    .bind(pedido.valor())
    .fetch_all(&mut *c)
    .await
    .map_err(error_almacen)?;
    let pedido_dominio = pedido_de(&estado, &moneda, items)?;
    let moneda = pedido_dominio.moneda();
    Ok(Leido {
        cargado: PedidoCargado {
            id: pedido,
            pedido: pedido_dominio,
            pagos: pagos_de(pagos, moneda)?,
            reembolsos: reembolsos_de(reembolsos, moneda)?,
        },
        items: para_el_enganche,
    })
}

/// Cambia el estado del pedido de `antes` a `despues` y anota su auditoría; exige que siga en `antes` (el bloqueo lo garantiza).
async fn pasar_pedido(
    c: &mut PgConnection,
    autor: &Autor,
    empresa: EmpresaId,
    pedido: PedidoId,
    antes: EstadoPedido,
    despues: EstadoPedido,
) -> Result<(), ErrorGuardar> {
    let hechas = sqlx::query(
        "UPDATE ventas.pedidos SET estado = $3 WHERE empresa_id = $1 AND id = $2 AND estado = $4",
    )
    .bind(empresa.valor())
    .bind(pedido.valor())
    .bind(despues.como_texto())
    .bind(antes.como_texto())
    .execute(&mut *c)
    .await
    .map_err(error_almacen)?
    .rows_affected();
    if hechas != 1 {
        return Err(ErrorVentas::TransicionInvalida {
            de: antes.como_texto(),
            a: despues.como_texto(),
        }
        .into());
    }
    if let Some(evento) = auditoria::al_cambiar_pedido(autor, empresa, pedido.valor(), antes, despues)? {
        auditoria::anotar(c, &evento).await?;
    }
    Ok(())
}

/// Inserta un pago nuevo y anota su auditoría.
async fn insertar_pago(
    c: &mut PgConnection,
    autor: &Autor,
    empresa: EmpresaId,
    pedido: PedidoId,
    pago: &Pago,
    extra: (Option<Uuid>, Option<&str>, Option<Uuid>),
) -> Result<(), ErrorGuardar> {
    sqlx::query(
        "INSERT INTO ventas.pagos (id, empresa_id, pedido_id, enlace_pago_id, via, monto, estado, id_externo, comprobante_id, recibido_en)
         VALUES ($1, $2, $3, $4, $5, $6::bigint::numeric / 100, $7, $8, $9, $10)",
    )
    .bind(pago.id())
    .bind(empresa.valor())
    .bind(pedido.valor())
    .bind(extra.0)
    .bind(pago.via().como_texto())
    .bind(pago.monto().centimos())
    .bind(pago.estado().como_texto())
    .bind(extra.1)
    .bind(extra.2)
    .bind(pago.recibido_en())
    .execute(&mut *c)
    .await
    .map_err(error_al_guardar)?;
    auditoria::anotar(
        c,
        &auditoria::al_crear_pago(autor, empresa, pedido.valor(), pago)?,
    )
    .await?;
    Ok(())
}

/// Guarda la revisión de un pago por revisar y, si la trae, la confirmación del pedido.
async fn guardar_revision(
    c: &mut PgConnection,
    autor: &Autor,
    empresa: EmpresaId,
    pedido: PedidoId,
    pago: &Pago,
    confirma: bool,
) -> Result<(), ErrorGuardar> {
    let hechas = sqlx::query(
        "UPDATE ventas.pagos SET estado = $3, revisado_por = $4, revisado_en = $5
         WHERE empresa_id = $1 AND id = $2 AND estado = 'por_revisar'",
    )
    .bind(empresa.valor())
    .bind(pago.id())
    .bind(pago.estado().como_texto())
    .bind(pago.revisado_por().map(kernel::UsuarioId::valor))
    .bind(pago.revisado_en())
    .execute(&mut *c)
    .await
    .map_err(error_al_guardar)?
    .rows_affected();
    if hechas != 1 {
        return Err(ErrorVentas::TransicionInvalida {
            de: "por_revisar",
            a: pago.estado().como_texto(),
        }
        .into());
    }
    if let Some(evento) = auditoria::al_revisar_pago(autor, empresa, pago)? {
        auditoria::anotar(c, &evento).await?;
    }
    if confirma {
        pasar_pedido(
            c,
            autor,
            empresa,
            pedido,
            EstadoPedido::Abierto,
            EstadoPedido::Confirmado,
        )
        .await?;
    }
    Ok(())
}

/// Guarda el rechazo de un reembolso pendiente (quién, cuándo y por qué) con su auditoría; exige que siga sin aprobar ni rechazar
/// (el bloqueo del pedido lo garantiza; si no, es la regla del dominio). No avisa al enganche: lo cobrado no cambia. La usa
/// [`aplicar`].
async fn rechazar_reembolso(
    c: &mut PgConnection,
    autor: &Autor,
    empresa: EmpresaId,
    id: ReembolsoId,
    reembolso: &ventas_domain::Reembolso,
) -> Result<(), ErrorGuardar> {
    let rechazo = reembolso
        .rechazado()
        .ok_or_else(|| corrupto("un reembolso rechazado sin rechazo"))?;
    let hechas = sqlx::query(
        "UPDATE ventas.reembolsos SET rechazado_por = $3, rechazado_en = $4, motivo_rechazo = $5
         WHERE empresa_id = $1 AND id = $2 AND aprobado_por IS NULL AND rechazado_por IS NULL",
    )
    .bind(empresa.valor())
    .bind(id.valor())
    .bind(rechazo.por.valor())
    .bind(rechazo.en)
    .bind(&rechazo.motivo)
    .execute(&mut *c)
    .await
    .map_err(error_al_guardar)?
    .rows_affected();
    if hechas != 1 {
        return Err(ErrorVentas::ReembolsoYaRechazado.into());
    }
    auditoria::anotar(
        c,
        &auditoria::al_rechazar_reembolso(autor, empresa, id.valor(), &rechazo.motivo)?,
    )
    .await?;
    Ok(())
}

/// Escribe el cambio con su auditoría y devuelve qué se le cuenta al enganche (puede ser más de una cosa).
async fn aplicar(
    c: &mut PgConnection,
    autor: &Autor,
    empresa: EmpresaId,
    leido: &Leido,
    cambio: &Cambio,
) -> Result<Vec<(TipoDeCambio, Option<PagoId>)>, ErrorGuardar> {
    let pedido = leido.cargado.id;
    let mut avisos = vec![];
    match cambio {
        Cambio::Anulado => {
            let antes = leido.cargado.pedido.estado();
            pasar_pedido(c, autor, empresa, pedido, antes, EstadoPedido::Anulado).await?;
            avisos.push((TipoDeCambio::PedidoAnulado, None));
        }
        Cambio::EnlaceRegistrado {
            id,
            enlace,
            codigo,
            enviado_en,
            vence_en,
        } => {
            sqlx::query(
                "INSERT INTO ventas.enlaces_pago (id, empresa_id, pedido_id, monto, url, vence_en, enviado_en, id_externo)
                 VALUES ($1, $2, $3, $4::bigint::numeric / 100, $5, $6, $7, $8)",
            )
            .bind(id.valor())
            .bind(empresa.valor())
            .bind(pedido.valor())
            .bind(enlace.monto().centimos())
            .bind(enlace.url())
            .bind(vence_en)
            .bind(enviado_en)
            .bind(codigo.as_ref().map(|c| c.como_texto()))
            .execute(&mut *c)
            .await
            .map_err(error_al_guardar)?;
            let evento = auditoria::al_crear_enlace(
                autor,
                empresa,
                id.valor(),
                pedido.valor(),
                enlace.monto().centimos(),
            )?;
            auditoria::anotar(c, &evento).await?;
        }
        Cambio::PagoRegistrado {
            pago,
            enlace,
            id_externo,
            comprobante,
        } => {
            let extra = (enlace.map(|e| e.valor()), id_externo.as_deref(), *comprobante);
            insertar_pago(c, autor, empresa, pedido, pago, extra).await?;
            if pago.estado() == EstadoPago::Aprobado {
                avisos.push((TipoDeCambio::PagoAprobado, Some(PagoId::desde(pago.id()))));
            }
        }
        Cambio::PagoRevisado {
            pago,
            confirma_pedido,
        } => {
            guardar_revision(c, autor, empresa, pedido, pago, *confirma_pedido).await?;
            let tipo = if pago.estado() == EstadoPago::Aprobado {
                TipoDeCambio::PagoAprobado
            } else {
                TipoDeCambio::PagoRechazado
            };
            avisos.push((tipo, Some(PagoId::desde(pago.id()))));
            if *confirma_pedido {
                avisos.push((TipoDeCambio::PedidoConfirmado, None));
            }
        }
        Cambio::ReembolsoRegistrado { id, reembolso } => {
            sqlx::query(
                "INSERT INTO ventas.reembolsos (id, empresa_id, pago_id, monto, motivo, solicitado_por)
                 VALUES ($1, $2, $3, $4::bigint::numeric / 100, $5, $6)",
            )
            .bind(id.valor())
            .bind(empresa.valor())
            .bind(reembolso.pago())
            .bind(reembolso.monto().centimos())
            .bind(reembolso.motivo())
            .bind(reembolso.solicitado_por().valor())
            .execute(&mut *c)
            .await
            .map_err(error_al_guardar)?;
            let evento = auditoria::al_crear_reembolso(
                autor,
                empresa,
                id.valor(),
                reembolso.pago(),
                reembolso.monto().centimos(),
            )?;
            auditoria::anotar(c, &evento).await?;
        }
        Cambio::ReembolsoAprobado { id, reembolso } => {
            let (por, en) = reembolso
                .aprobado()
                .ok_or_else(|| corrupto("un reembolso aprobado sin aprobador"))?;
            let hechas = sqlx::query(
                "UPDATE ventas.reembolsos SET aprobado_por = $3, aprobado_en = $4
                 WHERE empresa_id = $1 AND id = $2 AND aprobado_por IS NULL",
            )
            .bind(empresa.valor())
            .bind(id.valor())
            .bind(por.valor())
            .bind(en)
            .execute(&mut *c)
            .await
            .map_err(error_al_guardar)?
            .rows_affected();
            if hechas != 1 {
                return Err(ErrorVentas::ReembolsoYaAprobado.into());
            }
            auditoria::anotar(c, &auditoria::al_aprobar_reembolso(autor, empresa, id.valor())?).await?;
            avisos.push((TipoDeCambio::ReembolsoAprobado, None));
        }
        Cambio::ReembolsoRechazado { id, reembolso } => {
            rechazar_reembolso(c, autor, empresa, *id, reembolso).await?
        }
    }
    Ok(avisos)
}

/// Anula el pedido de un ítem dentro de una transacción ya abierta (la de cancelar una inscripción, aclarado 22 de la spec 020):
/// bloquea el pedido, lo carga, aplica [`ventas_domain::Pedido::anular`] y lo guarda con su auditoría con [`pasar_pedido`]. Si ya
/// estaba anulado no hace nada. No avisa al enganche: quien llama es el propio cambio de la inscripción. La usa
/// [`crate::anular_pedido_del_item_en`].
pub(crate) async fn anular_pedido_del_item(
    c: &mut PgConnection,
    autor: &Autor,
    empresa: EmpresaId,
    item: ItemPedidoId,
) -> Result<(), ErrorGuardar> {
    let pedido: Option<Uuid> = sqlx::query_scalar(
        "SELECT p.id FROM ventas.pedidos p JOIN ventas.pedido_items i ON i.empresa_id = p.empresa_id AND i.pedido_id = p.id
         WHERE i.empresa_id = $1 AND i.id = $2 FOR UPDATE OF p",
    )
    .bind(empresa.valor())
    .bind(item.valor())
    .fetch_optional(&mut *c)
    .await
    .map_err(error_almacen)?;
    let pedido = PedidoId::desde(pedido.ok_or(ErrorGuardar::NoExiste("el pedido"))?);
    let leido = cargar(c, empresa, pedido).await?;
    let antes = leido.cargado.pedido.estado();
    if antes == EstadoPedido::Anulado {
        return Ok(());
    }
    let mut anulado = leido.cargado.pedido.clone();
    anulado.anular()?;
    pasar_pedido(c, autor, empresa, pedido, antes, anulado.estado()).await
}

impl<H: AlCambiarPedido> ActualizarPedido for EscrituraVentasPg<H> {
    /// Hace lo que dice el módulo: bloquea, carga, decide con el cierre, escribe, avisa al enganche y confirma. Cualquier error
    /// antes de confirmar deshace todo (la transacción se descarta).
    async fn sobre_pedido<F>(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        objetivo: Objetivo,
        decidir: F,
    ) -> Result<Cambio, ErrorGuardar>
    where
        F: FnOnce(&PedidoCargado, Uuid) -> Result<Cambio, ErrorVentas> + Send,
    {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let pedido = bloquear(&mut tx, empresa, objetivo).await?;
        let leido = cargar(&mut tx, empresa, pedido).await?;
        let nuevo_id: Uuid = sqlx::query_scalar("SELECT uuidv7()")
            .fetch_one(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let cambio = decidir(&leido.cargado, nuevo_id)?;
        let avisos = aplicar(&mut tx, autor, empresa, &leido, &cambio).await?;
        for (tipo, pago) in avisos {
            let aviso = CambioDePedido {
                empresa,
                pedido,
                items: leido.items.clone(),
                tipo,
                autor: autor.clone(),
                pago,
            };
            self.enganche.al_cambiar(&mut tx, &aviso).await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(cambio)
    }
}
