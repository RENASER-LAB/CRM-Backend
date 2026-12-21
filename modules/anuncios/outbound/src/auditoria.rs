//! Cómo se anota en `anuncios.auditoria`: el evento común de [`kernel`] en la transacción del cambio. Nunca `secreto_ref`.

use kernel::{Autor, Cambios, EmpresaId, ErrorAlmacen, EventoAuditoria};
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

pub(crate) const SQL_INSERTAR: &str = plataforma::sql_insertar_auditoria!("anuncios");
pub(crate) const SQL_LEER: &str = plataforma::sql_leer_auditoria!("anuncios");

/// Anota `accion` sobre `entidad` con lo que quedó (`despues`) y, si se da, lo que había (`antes`).
pub(crate) async fn anotar(
    c: &mut PgConnection,
    autor: &Autor,
    empresa: EmpresaId,
    accion: &'static str,
    (entidad, id): (&'static str, Uuid),
    antes: Value,
    despues: Value,
) -> Result<(), ErrorAlmacen> {
    let cambios = Cambios::nuevo(antes, despues)
        .map_err(|e| ErrorAlmacen::Interno(format!("auditoría de anuncios inválida: {e}")))?;
    let evento = EventoAuditoria::nuevo(empresa, autor.clone(), accion, entidad)
        .sobre(id)
        .con_cambios(cambios);
    plataforma::auditoria::insertar(c, SQL_INSERTAR, &evento).await
}
