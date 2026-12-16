//! La fila de auditoría de este módulo (`ia.auditoria`): una función mínima que la inserta dentro de la transacción del
//! cambio. La forma de la tabla es común a todos los módulos (spec 013, sesión «crm backend»); cuando llegue el tipo común
//! `kernel::EventoAuditoria` con su puerto, esta función se reemplaza por ellos.

use kernel::{EmpresaId, ErrorAlmacen};
use plataforma::bd::error_almacen;
use sqlx::PgConnection;
use uuid::Uuid;

const SQL_AUDITAR: &str = "INSERT INTO ia.auditoria
        (empresa_id, actor_tipo, accion, entidad, entidad_id, cambios, resultado)
    VALUES ($1, 'sistema', $2, $3, $4, $5::text::jsonb, 'hecho')";

/// Un cambio hecho por el sistema. `cambios` es el JSON `{"antes": …, "despues": …}` con solo lo que cambió: nunca
/// secretos ni tokens.
pub(crate) struct CambioDelSistema<'a> {
    pub accion: &'a str,
    pub entidad: &'a str,
    pub entidad_id: Uuid,
    pub cambios: String,
}

/// Anota el cambio en `ia.auditoria` con la transacción del cambio mismo, para que o quedan los dos o ninguno. La usa
/// `EscrituraConexionesPg` al cambiar el estado de una conexión.
pub(crate) async fn registrar(
    tx: &mut PgConnection,
    empresa: EmpresaId,
    cambio: &CambioDelSistema<'_>,
) -> Result<(), ErrorAlmacen> {
    sqlx::query(SQL_AUDITAR)
        .bind(empresa.valor())
        .bind(cambio.accion)
        .bind(cambio.entidad)
        .bind(cambio.entidad_id)
        .bind(&cambio.cambios)
        .execute(tx)
        .await
        .map_err(error_almacen)?;
    Ok(())
}
