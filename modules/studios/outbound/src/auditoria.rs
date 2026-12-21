//! La fila de `studios.auditoria`, escrita en la misma transacción que el cambio que describe (041-R14). La usan `producciones`,
//! `materiales`, `perfiles` y `cola` al guardar. Nunca guarda secretos: `cambios` solo lleva estados y ids.

use kernel::{EmpresaId, ErrorAlmacen};
use plataforma::bd::error_almacen;
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use studios_application::ports::outbound::DatosAuditoria;
use uuid::Uuid;

/// Entidades que se anotan en `auditoria.entidad`.
pub(crate) const ENTIDAD_PRODUCCION: &str = "produccion";
pub(crate) const ENTIDAD_MATERIAL: &str = "material";
pub(crate) const ENTIDAD_PERFIL: &str = "perfil_marca";

/// Agrega la fila (el JSON viaja como texto y la base lo convierte) dentro de la transacción dada.
const SQL_AUDITORIA: &str = "INSERT INTO studios.auditoria
    (empresa_id, actor_tipo, usuario_id, accion, entidad, entidad_id, cambios, resultado)
    VALUES ($1, $2, $3, $4, $5, $6, $7::text::jsonb, 'hecho')";

/// Anota `datos` sobre `entidad`/`entidad_id` con lo que cambió. Si algo falla, la transacción entera se deshace.
pub(crate) async fn anotar(
    tx: &mut Transaction<'static, Postgres>,
    empresa: EmpresaId,
    datos: &DatosAuditoria,
    entidad: &'static str,
    entidad_id: Uuid,
    cambios: Value,
) -> Result<(), ErrorAlmacen> {
    sqlx::query(SQL_AUDITORIA)
        .bind(empresa.valor())
        .bind(datos.actor.como_texto())
        .bind(datos.usuario)
        .bind(datos.accion)
        .bind(entidad)
        .bind(entidad_id)
        .bind(cambios.to_string())
        .execute(&mut **tx)
        .await
        .map_err(error_almacen)?;
    Ok(())
}
