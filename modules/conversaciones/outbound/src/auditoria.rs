//! Cómo se anota en `conversaciones.auditoria` cada cambio (017-R16): arma el evento común de [`kernel`] y lo inserta con las
//! sentencias de `plataforma::auditoria` dentro de la transacción del cambio. En `cambios` van ids, estados y cantidades;
//! nunca el texto de un mensaje o de una nota, ni teléfonos ni nombres (datos personales).

use kernel::{Autor, Cambios, EmpresaId, ErrorAlmacen, ErrorAuditoria, EventoAuditoria};
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

/// El `INSERT` en `conversaciones.auditoria`.
pub(crate) const SQL_INSERTAR: &str = plataforma::sql_insertar_auditoria!("conversaciones");
/// El `SELECT` de una página de `conversaciones.auditoria`.
pub(crate) const SQL_LEER: &str = plataforma::sql_leer_auditoria!("conversaciones");

/// Lo que cambia es un chat: su `entidad_id` es el id del chat, como lo nombra la API (`…/conversaciones/{c}`).
pub(crate) const ENTIDAD_CHAT: &str = "conversacion";
/// Un mensaje (entrante, del equipo o del sistema, o su entrega).
pub(crate) const ENTIDAD_MENSAJE: &str = "mensaje";

/// Un error de armar el evento es una falla nuestra, no del dato: interno.
fn interno(e: ErrorAuditoria) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("auditoría de chats inválida: {e}"))
}

/// Los cambios de `antes` a `despues` (objetos o `null`), con la red de seguridad de [`Cambios::nuevo`] contra secretos.
pub(crate) fn cambios(antes: Value, despues: Value) -> Result<Cambios, ErrorAlmacen> {
    Cambios::nuevo(antes, despues).map_err(interno)
}

/// El evento de `accion` sobre `entidad` con ese id (si lo hay) y lo que cambió.
pub(crate) fn evento(
    empresa: EmpresaId,
    autor: &Autor,
    accion: &'static str,
    entidad: &'static str,
    id: Option<Uuid>,
    cambios: Cambios,
) -> EventoAuditoria {
    let e = EventoAuditoria::nuevo(empresa, autor.clone(), accion, entidad).con_cambios(cambios);
    match id {
        Some(id) => e.sobre(id),
        None => e,
    }
}

/// Inserta el evento en la transacción en curso, que ya está fijada a su empresa.
pub(crate) async fn anotar(
    conexion: &mut PgConnection,
    evento: &EventoAuditoria,
) -> Result<(), ErrorAlmacen> {
    plataforma::auditoria::insertar(conexion, SQL_INSERTAR, evento).await
}
