//! Cómo se anota en `seguimiento.auditoria` cada cambio de seguimiento (018-R15): arma el evento común de [`kernel`] con lo que
//! cambió. Lo usa `escritura.rs` dentro de la transacción del cambio; las sentencias son las de `plataforma::auditoria`. No se
//! guardan nombres, teléfonos ni textos libres (el motivo de pérdida, lo que se escribió en una interacción): la fila dice qué
//! cambió con etiquetas y con ids.

use kernel::{Autor, Cambios, EmpresaId, ErrorAlmacen, ErrorAuditoria, EventoAuditoria, UsuarioId};
use seguimiento_domain::{Etapa, NuevoLead, Oportunidad, TipoInteraccion};
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

/// El `INSERT` en `seguimiento.auditoria`.
pub(crate) const SQL_INSERTAR: &str = plataforma::sql_insertar_auditoria!("seguimiento");
/// El `SELECT` de una página de `seguimiento.auditoria`.
pub(crate) const SQL_LEER: &str = plataforma::sql_leer_auditoria!("seguimiento");

/// Lo que cambia casi siempre es una oportunidad; su `entidad_id` es su id, como la nombra la API.
const OPORTUNIDAD: &str = "oportunidad";
const TAREA: &str = "tarea";
const INTERACCION: &str = "interaccion";
const LEAD: &str = "lead";

/// Un error de armar el evento es una falla nuestra, no del dato: interno.
fn interno(e: ErrorAuditoria) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("auditoría de seguimiento inválida: {e}"))
}

/// Crear: antes no había nada; después, la marca, la etapa y el asesor con que nació.
pub(crate) fn al_crear(
    autor: &Autor,
    empresa: EmpresaId,
    oportunidad: &Oportunidad,
) -> Result<EventoAuditoria, ErrorAlmacen> {
    let despues = json!({
        "marca_id": oportunidad.marca.valor(),
        "etapa": oportunidad.etapa.como_texto(),
        "asesor_id": oportunidad.asesor.map(UsuarioId::valor),
    });
    let cambios = Cambios::nuevo(Value::Null, despues).map_err(interno)?;
    Ok(
        EventoAuditoria::nuevo(empresa, autor.clone(), "crear", OPORTUNIDAD)
            .sobre(oportunidad.id.valor())
            .con_cambios(cambios),
    )
}

/// Registrar un lead que llegó de una landing o de Meta: antes no había nada; después, por qué vía, si trae campaña, cuántas
/// respuestas, lo que calculó el servidor y si creó la oportunidad o reusó la abierta. Nunca el nombre, el teléfono, el correo,
/// las respuestas, el id externo ni el origen de la publicidad.
pub(crate) fn al_registrar_lead(
    autor: &Autor,
    empresa: EmpresaId,
    lead: Uuid,
    nuevo: &NuevoLead,
    oportunidad_nueva: bool,
) -> Result<EventoAuditoria, ErrorAlmacen> {
    let despues = json!({
        "via": nuevo.origen.como_texto(),
        "con_campana": nuevo.campana.is_some(),
        "respuestas": nuevo.respuestas.len(),
        "calificado": nuevo.calificado,
        "puntaje": nuevo.puntaje,
        "completo": nuevo.completo,
        "oportunidad_nueva": oportunidad_nueva,
    });
    let cambios = Cambios::nuevo(Value::Null, despues).map_err(interno)?;
    Ok(
        EventoAuditoria::nuevo(empresa, autor.clone(), "registrar_desde_landing", LEAD)
            .sobre(lead)
            .con_cambios(cambios),
    )
}

/// Completar un lead que había llegado incompleto: antes, que no estaba completo; después, que sí, cuántas respuestas traía este
/// envío y lo calculado por el servidor. Nunca el nombre, el teléfono, el correo, las respuestas ni el id externo.
pub(crate) fn al_completar_lead(
    autor: &Autor,
    empresa: EmpresaId,
    lead: Uuid,
    nuevo: &NuevoLead,
) -> Result<EventoAuditoria, ErrorAlmacen> {
    let antes = json!({ "completo": false });
    let despues = json!({
        "completo": true,
        "respuestas": nuevo.respuestas.len(),
        "calificado": nuevo.calificado,
        "puntaje": nuevo.puntaje,
    });
    let cambios = Cambios::nuevo(antes, despues).map_err(interno)?;
    Ok(
        EventoAuditoria::nuevo(empresa, autor.clone(), "completar_desde_landing", LEAD)
            .sobre(lead)
            .con_cambios(cambios),
    )
}

/// Mover de etapa: la etapa de antes y la de ahora (sin el motivo, que es texto libre). `None` si no cambió (pidió la que ya
/// tenía): no hay nada que anotar.
pub(crate) fn al_mover_de_etapa(
    autor: &Autor,
    empresa: EmpresaId,
    oportunidad: &Oportunidad,
    etapa_antes: Etapa,
) -> Result<Option<EventoAuditoria>, ErrorAlmacen> {
    let cambios = Cambios::diferencias([(
        "etapa",
        json!(etapa_antes.como_texto()),
        json!(oportunidad.etapa.como_texto()),
    )])
    .map_err(interno)?;
    Ok((!cambios.es_vacio()).then(|| {
        EventoAuditoria::nuevo(empresa, autor.clone(), "cambiar_etapa", OPORTUNIDAD)
            .sobre(oportunidad.id.valor())
            .con_cambios(cambios)
    }))
}

/// Cambiar el asesor: el de antes y el de ahora. `None` si es el mismo.
pub(crate) fn al_cambiar_asesor(
    autor: &Autor,
    empresa: EmpresaId,
    oportunidad: &Oportunidad,
    asesor_antes: Option<UsuarioId>,
) -> Result<Option<EventoAuditoria>, ErrorAlmacen> {
    let cambios = Cambios::diferencias([(
        "asesor_id",
        json!(asesor_antes.map(UsuarioId::valor)),
        json!(oportunidad.asesor.map(UsuarioId::valor)),
    )])
    .map_err(interno)?;
    Ok((!cambios.es_vacio()).then(|| {
        EventoAuditoria::nuevo(empresa, autor.clone(), "cambiar_asesor", OPORTUNIDAD)
            .sobre(oportunidad.id.valor())
            .con_cambios(cambios)
    }))
}

/// Cerrar la oportunidad cancela sus tareas pendientes: de `n` pendientes a ninguna.
pub(crate) fn al_cancelar_tareas(
    autor: &Autor,
    empresa: EmpresaId,
    oportunidad: &Oportunidad,
    n: i64,
) -> Result<EventoAuditoria, ErrorAlmacen> {
    let cambios = Cambios::diferencias([("tareas_pendientes", json!(n), json!(0))]).map_err(interno)?;
    Ok(
        EventoAuditoria::nuevo(empresa, autor.clone(), "cancelar_tareas", OPORTUNIDAD)
            .sobre(oportunidad.id.valor())
            .con_cambios(cambios),
    )
}

/// Reabrir la oportunidad arma su cadencia de nuevo: de ninguna tarea pendiente a `n`.
pub(crate) fn al_armar_cadencia(
    autor: &Autor,
    empresa: EmpresaId,
    oportunidad: &Oportunidad,
    n: i64,
) -> Result<EventoAuditoria, ErrorAlmacen> {
    let cambios = Cambios::diferencias([("tareas_pendientes", json!(0), json!(n))]).map_err(interno)?;
    Ok(
        EventoAuditoria::nuevo(empresa, autor.clone(), "armar_cadencia", OPORTUNIDAD)
            .sobre(oportunidad.id.valor())
            .con_cambios(cambios),
    )
}

/// Marcar una tarea como hecha: de no hecha a hecha. Solo se llama si de verdad cambió.
pub(crate) fn al_hacer_tarea(
    autor: &Autor,
    empresa: EmpresaId,
    tarea: Uuid,
) -> Result<EventoAuditoria, ErrorAlmacen> {
    let cambios = Cambios::diferencias([("hecha", json!(false), json!(true))]).map_err(interno)?;
    Ok(
        EventoAuditoria::nuevo(empresa, autor.clone(), "hacer_tarea", TAREA)
            .sobre(tarea)
            .con_cambios(cambios),
    )
}

/// Registrar una interacción: antes no había nada; después, de qué tipo es y de qué oportunidad (nunca su texto).
pub(crate) fn al_registrar_interaccion(
    autor: &Autor,
    empresa: EmpresaId,
    interaccion: Uuid,
    oportunidad: Uuid,
    tipo: TipoInteraccion,
) -> Result<EventoAuditoria, ErrorAlmacen> {
    let despues = json!({"tipo": tipo.como_texto(), "oportunidad_id": oportunidad});
    let cambios = Cambios::nuevo(Value::Null, despues).map_err(interno)?;
    Ok(
        EventoAuditoria::nuevo(empresa, autor.clone(), "registrar", INTERACCION)
            .sobre(interaccion)
            .con_cambios(cambios),
    )
}

/// La primera atención: la oportunidad pasa de sin atender a atendida.
pub(crate) fn al_atender(
    autor: &Autor,
    empresa: EmpresaId,
    oportunidad: Uuid,
) -> Result<EventoAuditoria, ErrorAlmacen> {
    let cambios = Cambios::diferencias([("atendida", json!(false), json!(true))]).map_err(interno)?;
    Ok(
        EventoAuditoria::nuevo(empresa, autor.clone(), "atender", OPORTUNIDAD)
            .sobre(oportunidad)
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
