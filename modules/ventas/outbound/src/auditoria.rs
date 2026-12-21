//! Cómo se anota en `ventas.auditoria` cada cambio de ventas: arma el evento común de [`kernel`] con lo que cambió. Lo usan
//! `escritura.rs`, `pedidos.rs` y `actualizar.rs` dentro de la transacción del cambio; las sentencias son las de
//! `plataforma::auditoria`. No se guardan motivos ni direcciones (texto libre): la fila dice qué cambió con etiquetas, montos y
//! ids.

use integraciones_api::CobroGuardado;
use kernel::{Autor, Cambios, EmpresaId, ErrorAlmacen, ErrorAuditoria, EventoAuditoria};
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;
use ventas_domain::{EstadoPago, EstadoPedido, Pago, Producto};

/// El `INSERT` en `ventas.auditoria`.
pub(crate) const SQL_INSERTAR: &str = plataforma::sql_insertar_auditoria!("ventas");
/// El `SELECT` de una página de `ventas.auditoria`, para `GET …/auditoria` (lo usa la lectura de ventas).
pub(crate) const SQL_LEER: &str = plataforma::sql_leer_auditoria!("ventas");

const PRODUCTO: &str = "producto";
const PEDIDO: &str = "pedido";
const ENLACE: &str = "enlace_pago";
const COBRO: &str = "cobro_directo";
const PAGO: &str = "pago";
const REEMBOLSO: &str = "reembolso";

/// Un error de armar el evento es una falla nuestra, no del dato: interno.
fn interno(e: ErrorAuditoria) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("auditoría de ventas inválida: {e}"))
}

/// Un evento de creación: antes no había nada; después, `despues`.
fn creacion(
    autor: &Autor,
    empresa: EmpresaId,
    entidad: &'static str,
    id: Uuid,
    despues: Value,
) -> Result<EventoAuditoria, ErrorAlmacen> {
    let cambios = Cambios::nuevo(Value::Null, despues).map_err(interno)?;
    Ok(EventoAuditoria::nuevo(empresa, autor.clone(), "crear", entidad)
        .sobre(id)
        .con_cambios(cambios))
}

/// Un evento de cambio con las diferencias dadas; `None` si no cambió nada.
fn cambio(
    autor: &Autor,
    empresa: EmpresaId,
    accion: &'static str,
    entidad: &'static str,
    id: Uuid,
    diferencias: Vec<(&'static str, Value, Value)>,
) -> Result<Option<EventoAuditoria>, ErrorAlmacen> {
    let cambios = Cambios::diferencias(diferencias).map_err(interno)?;
    Ok((!cambios.es_vacio()).then(|| {
        EventoAuditoria::nuevo(empresa, autor.clone(), accion, entidad)
            .sobre(id)
            .con_cambios(cambios)
    }))
}

/// Crear un producto: su marca, tipo, precio, moneda y estado.
pub(crate) fn al_crear_producto(
    autor: &Autor,
    empresa: EmpresaId,
    id: Uuid,
    p: &Producto,
) -> Result<EventoAuditoria, ErrorAlmacen> {
    let despues = json!({
        "marca_id": p.marca().valor(),
        "tipo": p.tipo().como_texto(),
        "precio_centimos": p.precio().centimos(),
        "moneda": p.precio().moneda().como_texto(),
        "estado": p.estado().como_texto(),
    });
    creacion(autor, empresa, PRODUCTO, id, despues)
}

/// Cambiar un producto: nombre, precio, responsable y estado, solo lo que cambió.
pub(crate) fn al_cambiar_producto(
    autor: &Autor,
    empresa: EmpresaId,
    id: Uuid,
    antes: &Producto,
    despues: &Producto,
) -> Result<Option<EventoAuditoria>, ErrorAlmacen> {
    let diferencias = vec![
        ("nombre", json!(antes.nombre()), json!(despues.nombre())),
        (
            "precio_centimos",
            json!(antes.precio().centimos()),
            json!(despues.precio().centimos()),
        ),
        (
            "responsable_id",
            json!(antes.responsable().map(kernel::UsuarioId::valor)),
            json!(despues.responsable().map(kernel::UsuarioId::valor)),
        ),
        (
            "estado",
            json!(antes.estado().como_texto()),
            json!(despues.estado().como_texto()),
        ),
    ];
    cambio(autor, empresa, "cambiar", PRODUCTO, id, diferencias)
}

/// Crear un pedido: moneda, cuántos ítems y el total con que nació.
pub(crate) fn al_crear_pedido(
    autor: &Autor,
    empresa: EmpresaId,
    id: Uuid,
    pedido: &ventas_domain::Pedido,
) -> Result<EventoAuditoria, ErrorAlmacen> {
    let despues = json!({
        "moneda": pedido.moneda().como_texto(),
        "items": pedido.items().len(),
        "total_centimos": pedido.total().centimos(),
    });
    creacion(autor, empresa, PEDIDO, id, despues)
}

/// Cambiar el estado del pedido (confirmarlo o anularlo): el de antes y el de ahora.
pub(crate) fn al_cambiar_pedido(
    autor: &Autor,
    empresa: EmpresaId,
    id: Uuid,
    antes: EstadoPedido,
    despues: EstadoPedido,
) -> Result<Option<EventoAuditoria>, ErrorAlmacen> {
    let accion = if despues == EstadoPedido::Anulado {
        "anular"
    } else {
        "confirmar"
    };
    let diferencias = vec![("estado", json!(antes.como_texto()), json!(despues.como_texto()))];
    cambio(autor, empresa, accion, PEDIDO, id, diferencias)
}

/// Registrar un enlace de pago: de qué pedido y por cuánto (nunca su dirección).
pub(crate) fn al_crear_enlace(
    autor: &Autor,
    empresa: EmpresaId,
    id: Uuid,
    pedido: Uuid,
    monto_centimos: i64,
) -> Result<EventoAuditoria, ErrorAlmacen> {
    creacion(
        autor,
        empresa,
        ENLACE,
        id,
        json!({"pedido_id": pedido, "monto_centimos": monto_centimos}),
    )
}

/// Configurar o cambiar con qué cobra una marca (o toda la empresa, sin marca): los datos y los medios de antes y de ahora.
pub(crate) fn al_cambiar_cobro(
    autor: &Autor,
    empresa: EmpresaId,
    id: Uuid,
    marca: Option<kernel::MarcaId>,
    antes: Option<&CobroGuardado>,
    despues: &CobroGuardado,
) -> Result<Option<EventoAuditoria>, ErrorAlmacen> {
    let Some(antes) = antes else {
        let nuevo = json!({
            "marca_id": marca.map(kernel::MarcaId::valor), "datos": despues.datos, "medios": despues.medios,
        });
        return creacion(autor, empresa, COBRO, id, nuevo).map(Some);
    };
    let diferencias = vec![
        ("datos", antes.datos.clone(), despues.datos.clone()),
        ("medios", json!(antes.medios), json!(despues.medios)),
    ];
    cambio(autor, empresa, "cambiar", COBRO, id, diferencias)
}

/// Registrar un pago: de qué pedido, por qué vía, cuánto y en qué estado nació.
pub(crate) fn al_crear_pago(
    autor: &Autor,
    empresa: EmpresaId,
    pedido: Uuid,
    pago: &Pago,
) -> Result<EventoAuditoria, ErrorAlmacen> {
    let despues = json!({
        "pedido_id": pedido,
        "via": pago.via().como_texto(),
        "monto_centimos": pago.monto().centimos(),
        "estado": pago.estado().como_texto(),
    });
    creacion(autor, empresa, PAGO, pago.id(), despues)
}

/// Revisar un pago: de por revisar a aprobado o rechazado.
pub(crate) fn al_revisar_pago(
    autor: &Autor,
    empresa: EmpresaId,
    pago: &Pago,
) -> Result<Option<EventoAuditoria>, ErrorAlmacen> {
    let accion = if pago.estado() == EstadoPago::Aprobado {
        "aprobar"
    } else {
        "rechazar"
    };
    let diferencias = vec![(
        "estado",
        json!(EstadoPago::PorRevisar.como_texto()),
        json!(pago.estado().como_texto()),
    )];
    cambio(autor, empresa, accion, PAGO, pago.id(), diferencias)
}

/// Registrar un reembolso: de qué pago y por cuánto (nunca su motivo).
pub(crate) fn al_crear_reembolso(
    autor: &Autor,
    empresa: EmpresaId,
    id: Uuid,
    pago: Uuid,
    monto_centimos: i64,
) -> Result<EventoAuditoria, ErrorAlmacen> {
    creacion(
        autor,
        empresa,
        REEMBOLSO,
        id,
        json!({"pago_id": pago, "monto_centimos": monto_centimos}),
    )
}

/// Aprobar un reembolso: de sin aprobar a aprobado.
pub(crate) fn al_aprobar_reembolso(
    autor: &Autor,
    empresa: EmpresaId,
    id: Uuid,
) -> Result<EventoAuditoria, ErrorAlmacen> {
    let cambios = Cambios::diferencias([("aprobado", json!(false), json!(true))]).map_err(interno)?;
    Ok(
        EventoAuditoria::nuevo(empresa, autor.clone(), "aprobar", REEMBOLSO)
            .sobre(id)
            .con_cambios(cambios),
    )
}

/// Rechazar un reembolso: de pendiente a rechazado, con el motivo (aclarado 24 de la spec 020).
pub(crate) fn al_rechazar_reembolso(
    autor: &Autor,
    empresa: EmpresaId,
    id: Uuid,
    motivo: &str,
) -> Result<EventoAuditoria, ErrorAlmacen> {
    let cambios = Cambios::nuevo(
        json!({"rechazado": false}),
        json!({"rechazado": true, "motivo_rechazo": motivo}),
    )
    .map_err(interno)?;
    Ok(
        EventoAuditoria::nuevo(empresa, autor.clone(), "rechazar", REEMBOLSO)
            .sobre(id)
            .con_cambios(cambios),
    )
}

/// Inserta el evento en la transacción en curso, que ya está fijada a su empresa.
pub(crate) async fn anotar(
    transaccion: &mut PgConnection,
    evento: &EventoAuditoria,
) -> Result<(), ErrorAlmacen> {
    plataforma::auditoria::insertar(transaccion, SQL_INSERTAR, evento).await
}
