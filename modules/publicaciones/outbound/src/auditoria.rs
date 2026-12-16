//! La fila de auditoría de `publicaciones.auditoria`, escrita en la misma transacción que el cambio que describe. Las usan
//! `escritura.rs` en cada operación que recibe [`DatosAuditoria`]. Nunca guarda secretos: `cambios` solo lleva estados,
//! órdenes y ids.

use kernel::{EmpresaId, ErrorAlmacen};
use plataforma::bd::error_almacen;
use publicaciones_application::ports::outbound::DatosAuditoria;
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

/// Entidad que se anota en `auditoria.entidad`.
pub(crate) const ENTIDAD_PUBLICACION: &str = "publicacion";

/// El resultado de una operación que se hizo (las negadas no llegan aquí: no cambian nada que guardar).
const RESULTADO_HECHO: &str = "hecho";

/// Agrega la fila (el JSON viaja como texto y la base lo convierte: el crate `sqlx` del proyecto no trae la feature `json`) de auditoría dentro de la transacción dada.
const SQL_AUDITORIA: &str = "INSERT INTO publicaciones.auditoria
    (empresa_id, actor_tipo, usuario_id, accion, entidad, entidad_id, cambios, herramienta, resultado, id_pedido)
    VALUES ($1, $2, $3, $4, $5, $6, $7::text::jsonb, $8, $9, $10)";

/// Anota `datos` con lo que cambió (`cambios`, de la forma `{"antes": …, "despues": …}`) sobre la publicación `entidad_id`.
/// Si algo falla, la transacción entera se deshace: no queda un cambio sin su rastro.
pub(crate) async fn anotar(
    tx: &mut Transaction<'static, Postgres>,
    empresa: EmpresaId,
    datos: &DatosAuditoria,
    entidad_id: Uuid,
    cambios: Value,
) -> Result<(), ErrorAlmacen> {
    sqlx::query(SQL_AUDITORIA)
        .bind(empresa.valor())
        .bind(datos.actor.como_texto())
        .bind(datos.usuario)
        .bind(&datos.accion)
        .bind(ENTIDAD_PUBLICACION)
        .bind(entidad_id)
        .bind(cambios.to_string())
        .bind(datos.herramienta.as_deref())
        .bind(RESULTADO_HECHO)
        .bind(datos.id_pedido.as_deref())
        .execute(&mut **tx)
        .await
        .map_err(error_almacen)?;
    Ok(())
}
