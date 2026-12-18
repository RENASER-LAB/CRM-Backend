//! Cómo se anota en `eventos.auditoria` cada cambio de eventos: arma el evento común de [`kernel`] y lo inserta en la transacción
//! del cambio. No se guardan textos libres de personas: la fila dice qué cambió con etiquetas, horas e ids.

use kernel::{Autor, Cambios, EmpresaId, ErrorAlmacen, ErrorAuditoria, EventoAuditoria};
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

/// El `INSERT` en `eventos.auditoria`.
pub(crate) const SQL_INSERTAR: &str = plataforma::sql_insertar_auditoria!("eventos");
/// La lectura de la auditoría de una empresa, para `GET …/auditoria` (la usa la lectura de eventos).
pub(crate) const SQL_LEER: &str = plataforma::sql_leer_auditoria!("eventos");

pub(crate) const EVENTO: &str = "evento";
pub(crate) const FECHA: &str = "fecha_evento";
pub(crate) const INSCRIPCION: &str = "inscripcion";
pub(crate) const ESPERA: &str = "lista_espera";
pub(crate) const RECORDATORIO: &str = "recordatorio";

/// Un error de armar el evento es una falla nuestra, no del dato: interno.
fn interno(e: ErrorAuditoria) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("auditoría de eventos inválida: {e}"))
}

/// Anota una creación: antes no había nada; después, `despues`.
pub(crate) async fn al_crear(
    c: &mut PgConnection,
    autor: &Autor,
    empresa: EmpresaId,
    entidad: &'static str,
    id: Uuid,
    despues: Value,
) -> Result<(), ErrorAlmacen> {
    let cambios = Cambios::nuevo(Value::Null, despues).map_err(interno)?;
    let evento = EventoAuditoria::nuevo(empresa, autor.clone(), "crear", entidad)
        .sobre(id)
        .con_cambios(cambios);
    plataforma::auditoria::insertar(c, SQL_INSERTAR, &evento).await
}

/// Anota un cambio con las diferencias dadas (campo, antes, después). Sin diferencias no anota nada.
pub(crate) async fn al_cambiar(
    c: &mut PgConnection,
    autor: &Autor,
    empresa: EmpresaId,
    accion: &'static str,
    entidad: &'static str,
    id: Uuid,
    diferencias: Vec<(&'static str, Value, Value)>,
) -> Result<(), ErrorAlmacen> {
    if diferencias.is_empty() {
        return Ok(());
    }
    let cambios = Cambios::diferencias(diferencias).map_err(interno)?;
    let evento = EventoAuditoria::nuevo(empresa, autor.clone(), accion, entidad)
        .sobre(id)
        .con_cambios(cambios);
    plataforma::auditoria::insertar(c, SQL_INSERTAR, &evento).await
}
