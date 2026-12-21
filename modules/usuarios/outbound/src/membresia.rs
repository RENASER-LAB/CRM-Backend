//! El id de la membresía de una persona, para las tablas de otros módulos que apuntan a `usuarios.membresias (empresa_id, id)`.

use kernel::{EmpresaId, ErrorAlmacen, UsuarioId};
use plataforma::bd::error_almacen;
use sqlx::PgConnection;
use uuid::Uuid;

/// El id de la membresía activa de la persona en la empresa, en la transacción de `conexion` (ya fijada a ella); `None` si no la tiene.
/// La usa `apps/api` al unir módulos en una misma transacción.
pub async fn membresia_activa_en(
    conexion: &mut PgConnection,
    empresa: EmpresaId,
    usuario: UsuarioId,
) -> Result<Option<Uuid>, ErrorAlmacen> {
    sqlx::query_scalar(
        "SELECT id FROM usuarios.membresias WHERE empresa_id = $1 AND usuario_id = $2 AND estado = 'activa'",
    )
    .bind(empresa.valor())
    .bind(usuario.valor())
    .fetch_optional(conexion)
    .await
    .map_err(error_almacen)
}
