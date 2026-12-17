//! Lo que hay que cuidar cuando alguien deja de ser Administrador activo (013-R15, 013-R16): que la empresa conserve al menos
//! uno y que sus invitaciones pendientes con rol de Administrador se anulen. Lo usa `escritura.rs` dentro de la transacción de
//! cambiar el rol o suspender; los dos casos van detrás de un candado por empresa para que dos Administradores que se suspenden
//! entre ellos a la vez no dejen la empresa sin ninguno (el mismo patrón de candado de aviso que las altas de invitaciones).

use crate::invitaciones::anular_las_de_administrador;
use kernel::{Autor, EmpresaId, ErrorAlmacen, ROL_ADMINISTRADOR, UsuarioId};
use plataforma::bd::error_almacen;
use sqlx::PgConnection;
use usuarios_application::ports::outbound::ErrorGuardar;

/// Toma, hasta el fin de la transacción, el candado de los Administradores de esa empresa (`pg_advisory_xact_lock`): quien
/// cambia o suspende a alguien espera a que termine el que ya lo hace, y lo que lee después ya ve lo que el otro confirmó. Va
/// ANTES del `UPDATE` de [`crate::escritura`] porque todavía no se sabe si la persona es Administrador.
pub(crate) async fn bloquear(tx: &mut PgConnection, empresa: EmpresaId) -> Result<(), ErrorAlmacen> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("usuarios.administradores:{}", empresa.valor()))
        .execute(tx)
        .await
        .map_err(error_almacen)?;
    Ok(())
}

/// Con la escritura ya hecha en la misma transacción y el candado tomado: cuenta los Administradores ACTIVOS que quedan (la
/// sentencia arranca después del candado, así que ve lo que otro confirmó) y, si no queda ninguno, es
/// [`ErrorGuardar::UltimoAdministrador`] y quien llama sale sin confirmar. Si queda alguno, anula con
/// [`anular_las_de_administrador`] las invitaciones de Administrador que `usuario` dejó pendientes.
pub(crate) async fn al_dejar_de_administrar(
    tx: &mut PgConnection,
    autor: &Autor,
    empresa: EmpresaId,
    usuario: UsuarioId,
) -> Result<(), ErrorGuardar> {
    let quedan: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM usuarios.membresias m
         JOIN usuarios.roles r ON r.empresa_id = m.empresa_id AND r.id = m.rol_id
         WHERE m.empresa_id = $1 AND m.estado = 'activa' AND r.es_sistema AND r.nombre = $2",
    )
    .bind(empresa.valor())
    .bind(ROL_ADMINISTRADOR)
    .fetch_one(&mut *tx)
    .await
    .map_err(error_almacen)?;
    if quedan == 0 {
        return Err(ErrorGuardar::UltimoAdministrador);
    }
    anular_las_de_administrador(tx, autor, empresa, usuario).await?;
    Ok(())
}
