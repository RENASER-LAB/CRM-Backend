//! Cómo se anota en `campanas.auditoria`: el evento común de [`kernel`] en la transacción del cambio. Nunca la frase ni el texto
//! completo de la landing, ni datos de personas: solo qué cambió.

use kernel::{Autor, Cambios, EmpresaId, ErrorAlmacen, EventoAuditoria};
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

pub(crate) const SQL_INSERTAR: &str = plataforma::sql_insertar_auditoria!("campanas");
pub(crate) const SQL_LEER: &str = plataforma::sql_leer_auditoria!("campanas");

/// Anota `accion` sobre la campaña con lo de antes y lo de después.
pub(crate) async fn anotar(
    c: &mut PgConnection,
    autor: &Autor,
    empresa: EmpresaId,
    accion: &'static str,
    campana: Uuid,
    antes: Value,
    despues: Value,
) -> Result<(), ErrorAlmacen> {
    let cambios = Cambios::nuevo(antes, despues)
        .map_err(|e| ErrorAlmacen::Interno(format!("auditoría de campañas inválida: {e}")))?;
    let evento = EventoAuditoria::nuevo(empresa, autor.clone(), accion, "campana")
        .sobre(campana)
        .con_cambios(cambios);
    plataforma::auditoria::insertar(c, SQL_INSERTAR, &evento).await
}
